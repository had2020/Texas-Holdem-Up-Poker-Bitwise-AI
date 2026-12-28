//! Entry point for the TernaryUltronic Chipzen bot binary.
//!
//! All strategy logic (`MyBot`, `impl Bot for MyBot`, and `fn decide`) lives
//! directly in `src/main.rs` to satisfy Chipzen's static validator.

mod eval;
mod helpers;
mod nnet;

use crate::eval::*;
use crate::helpers::*;
use crate::nnet::*;
use chipzen_bot::{
    run_bot, run_external_cli, Action, Bot, Card, EnvName, GameState, RunBotOptions,
    RunExternalArgs,
};
use std::io::{stderr, Write};
use std::path::Path;

const CHAMPION_PATH: &str = "champions/ternary_ultronic_merge3.bin";

#[inline(always)]
fn to_thermometer_u64(val: u64) -> u64 {
    let clamped = val.min(64);
    let mask = ((clamped != 0) as u64).wrapping_neg();
    let shift = 64_u64.wrapping_sub(clamped) & 63;
    (u64::MAX >> shift) & mask
}

#[inline(always)]
fn to_thermometer_u32(val: u32) -> u32 {
    let clamped = val.min(32);
    let mask = ((clamped != 0) as u32).wrapping_neg();
    let shift = 32_u32.wrapping_sub(clamped) & 31;
    (u32::MAX >> shift) & mask
}

#[inline(always)]
fn pack_inputs(
    player_chips: u64,
    enemy_chips: u64,
    player_bet: u32,
    enemy_bet: u32,
    flop_stage: u64,
    hole_rank: u64,
    turn_attn: u64,
) -> [u64; 8] {
    let full_pot = (player_bet as u64) + (enemy_bet as u64);
    let effective_stack = player_chips.min(enemy_chips);

    [
        to_thermometer_u64(player_chips),
        to_thermometer_u64(enemy_chips),
        (to_thermometer_u32(player_bet) as u64) | ((to_thermometer_u32(enemy_bet) as u64) << 32),
        to_thermometer_u64(full_pot),
        to_thermometer_u64(effective_stack),
        flop_stage,
        hole_rank,
        turn_attn,
    ]
}

/// Zero-allocation replacement for `live_seats` using a stack bitmask (supports up to 64 seats).
#[inline(always)]
#[allow(dead_code)]
fn live_seats_mask(state: &GameState) -> u64 {
    let mut mask: u64 = (1u64 << state.your_seat) | (1u64 << state.dealer_seat);
    let mut opp_idx = 0usize;
    let total_seats = state.opponent_stacks.len() + 1;

    for seat in 0..total_seats {
        if seat as i64 == state.your_seat {
            continue;
        }
        let stack = state.opponent_stacks[opp_idx];
        opp_idx += 1;
        if stack > 0
            || state
                .action_history
                .iter()
                .any(|entry| entry.seat == seat as i64)
        {
            mask |= 1u64 << seat;
        }
    }
    mask
}

/// Cache-line aligned bot state; `net` lives on the heap to keep stack frames tiny.
#[repr(align(64))]
pub struct MyBot {
    net: Box<NueralNet>,
    prev_attn: u64,
    last_hand_id: u64,
}

impl Default for MyBot {
    fn default() -> Self {
        Self::new()
    }
}

impl MyBot {
    pub fn new() -> Self {
        let path = Path::new(CHAMPION_PATH);
        let net: Box<NueralNet> = NueralNet::load(path)
            .unwrap_or_else(|_| Box::new(NueralNet::new(0x9E37_79B9_7F4A_7C15)));

        Self {
            net,
            prev_attn: 0,
            last_hand_id: u64::MAX,
        }
    }

    /// Normalize Chipzen `Card` to your engine's `u16` format.
    #[inline(always)]
    fn parse_card(card: &Card) -> u16 {
        let s = card.to_string();
        let bytes = s.as_bytes();
        if bytes.len() < 2 {
            return 0;
        }
        let rank: u16 = match bytes[0] {
            b'2'..=b'9' => (bytes[0] - b'0') as u16,
            b'T' | b't' => 10,
            b'J' | b'j' => 11,
            b'Q' | b'q' => 12,
            b'K' | b'k' => 13,
            b'A' | b'a' => 14,
            _ => 0,
        };
        let suit: u16 = match bytes[1] {
            b'c' | b'C' => 0,
            b'd' | b'D' => 1,
            b'h' | b'H' => 2,
            b's' | b'S' => 3,
            _ => 0,
        };
        (suit << 4) | rank
    }

    /// Branchless check against `valid_actions` via bitmask.
    #[inline(always)]
    fn valid_actions_mask(valid: &[String]) -> u8 {
        let mut mask = 0u8;
        for a in valid {
            match a.as_str() {
                "fold" => mask |= 0b0001,
                "check" => mask |= 0b0010,
                "call" => mask |= 0b0100,
                "raise" => mask |= 0b1000,
                "all_in" => mask |= 0b10000,
                _ => {}
            }
        }
        mask
    }
}

impl Bot for MyBot {
    fn decide(&mut self, state: &GameState) -> Action {
        // Reset recurrent attention bit on a new hand
        if state.hand_number as u64 != self.last_hand_id {
            self.last_hand_id = state.hand_number as u64;
            self.prev_attn = 0;
        }

        // 1. Scale stacks/bets to the [0..64] and [0..32] thermometer range
        let bb = 2_u64;
        let my_chips = ((state.your_stack.max(0) as u64) / bb).min(64);
        let max_opp_chips = state
            .opponent_stacks
            .iter()
            .copied()
            .filter(|&s| s > 0)
            .max()
            .unwrap_or(0) as u64;
        let opp_chips = (max_opp_chips / bb).min(64);

        let half_pot = (state.pot.max(0) as u64) / 2;
        let my_bet = (half_pot / bb).min(32) as u32;
        let opp_bet = (half_pot / bb).min(32) as u32;

        // 2. Pack hole & board cards
        let h0 = state.hole_cards.first().map(Self::parse_card).unwrap_or(0);
        let h1 = state.hole_cards.get(1).map(Self::parse_card).unwrap_or(0);
        let hole_raw = (h0 as u64) | ((h1 as u64) << 16);

        let f0 = state.board.first().map(Self::parse_card).unwrap_or(0);
        let f1 = state.board.get(1).map(Self::parse_card).unwrap_or(0);
        let f2 = state.board.get(2).map(Self::parse_card).unwrap_or(0);
        let t0 = state.board.get(3).map(Self::parse_card).unwrap_or(0);
        let r0 = state.board.get(4).map(Self::parse_card).unwrap_or(0);

        let (flop_stage, hole_rank, turn_river) = match state.board.len() {
            0..=2 => (0u64, hole_raw, 0u64),
            3 => {
                let rank = hand_rank_eval(f0, f1, f2, h0, h1) as u64;
                let base = (f0 as u64) | ((f1 as u64) << 16) | ((f2 as u64) << 32);
                (
                    base | ((RoundStage::Flop as u64) << 48),
                    hole_raw | (rank << 32),
                    0u64,
                )
            }
            4 => {
                let rank = hand_rank_eval(f0, f1, f2, h0, h1) as u64;
                let base = (f0 as u64) | ((f1 as u64) << 16) | ((f2 as u64) << 32);
                (
                    base | ((RoundStage::Turn as u64) << 48),
                    hole_raw | (rank << 32),
                    t0 as u64,
                )
            }
            _ => {
                let rank = hand_rank_eval(f0, f1, f2, h0, h1) as u64;
                let base = (f0 as u64) | ((f1 as u64) << 16) | ((f2 as u64) << 32);
                (
                    base | ((RoundStage::River as u64) << 48),
                    hole_raw | (rank << 32),
                    (t0 as u64) | ((r0 as u64) << 16),
                )
            }
        };

        // 3. Forward pass in packed registers
        let inputs = pack_inputs(
            my_chips,
            opp_chips,
            my_bet,
            opp_bet,
            flop_stage,
            hole_rank,
            turn_river | (self.prev_attn << 32),
        );
        let out = self.net.full_forward(inputs);
        self.prev_attn = out >> 31;

        // 4. Decode 2-bit action + popcnt bet sizing
        let raw_action = out & 0b11;
        let bet_bits = (out >> 2) & 0x3FF;
        let valid = Self::valid_actions_mask(&state.valid_actions);

        match raw_action {
            0b00 => {
                if valid & 0b0010 != 0 {
                    Action::Check
                } else if valid & 0b0001 != 0 {
                    Action::Fold
                } else {
                    Action::Call
                }
            }
            0b01 | 0b10 => {
                if valid & 0b0010 != 0 {
                    Action::Check
                } else if valid & 0b0100 != 0 {
                    Action::Call
                } else {
                    Action::Fold
                }
            }
            _ => {
                if valid & 0b1000 != 0 {
                    if state.is_all_in_only_raise() {
                        Action::Raise(state.max_raise as u64)
                    } else {
                        let min_r = state.min_raise.min(state.max_raise) as u64;
                        let max_r = state.max_raise as u64;
                        let span = max_r.saturating_sub(min_r);
                        let target = min_r + (span * (bet_bits.count_ones() as u64)) / 10;
                        Action::Raise(target.clamp(min_r, max_r))
                    }
                } else if valid & 0b10000 != 0 {
                    Action::AllIn
                } else if valid & 0b0100 != 0 {
                    Action::Call
                } else {
                    Action::Check
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), chipzen_bot::Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.first().map(String::as_str) == Some("run-external") {
        return run_external_mode(&args[1..]).await.map(|_| ());
    }

    let url = args
        .first()
        .cloned()
        .or_else(|| std::env::var("CHIPZEN_WS_URL").ok())
        .unwrap_or_else(|| {
            let _ = writeln!(
                stderr(),
                "error: CHIPZEN_WS_URL not set and no URL passed on the command line"
            );
            std::process::exit(1);
        });

    let options = RunBotOptions {
        token: std::env::var("CHIPZEN_TOKEN").ok(),
        ticket: std::env::var("CHIPZEN_TICKET").ok(),
        ..Default::default()
    };

    run_bot(&url, MyBot::new(), options).await.map(|_| ())
}

/// Parse `run-external` flags and play. A fresh `MyBot` per match.
async fn run_external_mode(flags: &[String]) -> Result<(), chipzen_bot::Error> {
    let mut args = RunExternalArgs::new();
    let mut i = 0;
    while i < flags.len() {
        match flags[i].as_str() {
            "--env" => {
                i += 1;
                args.env = flags.get(i).and_then(|e| EnvName::parse(e));
            }
            "--token" => {
                i += 1;
                args.token = flags.get(i).cloned();
            }
            "--bot-id" => {
                i += 1;
                args.bot_id = flags.get(i).cloned();
            }
            "--max-matches" => {
                i += 1;
                args.max_matches = flags.get(i).and_then(|v| v.parse().ok());
            }
            "--no-safe-mode" => args.safe_mode = false,
            other => {
                let _ = writeln!(stderr(), "warning: ignoring unknown flag {other:?}");
            }
        }
        i += 1;
    }
    let results = run_external_cli(MyBot::new, args).await?;
    let _ = writeln!(stderr(), "played {} match(es)", results.len());
    Ok(())
}
