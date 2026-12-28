use crate::eval::*;
use crate::helpers::*;
use crate::nnet::*;
use krak_net_ml::prng_helpers::splitmix64;
use rand::random;
use std::path::Path;
use std::sync::{Arc, Barrier, Mutex};
use std::time::Instant;

#[derive(Copy, Clone, Default)]
pub struct MatchStats {
    pub player_rating: i64,
    pub enemy_rating: i64,
    pub player_wins: u32,
    pub enemy_wins: u32,
    pub folds: u32,
    pub showdowns: u32,
    pub total_pot: u64,
}

#[inline(always)]
fn to_thermometer_u64(val: u64) -> u64 {
    let clamped = val.min(64);
    // Branchless: when clamped == 0, mask is 0; otherwise all 1s.
    // Prevents UB / wrap-around shift misbehavior on clamped == 0 without a branch.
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

#[inline(always)]
fn step_agent(
    net: &mut NueralNet,
    my_chips: u64,
    opp_chips: u64,
    my_bet: u32,
    opp_bet: u32,
    flop_stage: u64,
    hole_rank: u64,
    turn_river: u64,
    prev_attn: u64,
) -> (u64, u64, u32, u64) {
    let inputs = pack_inputs(
        my_chips,
        opp_chips,
        my_bet,
        opp_bet,
        flop_stage,
        hole_rank,
        turn_river | (prev_attn << 32),
    );

    let out = net.full_forward(inputs);

    // 2-bit action space: 0b00 = fold, 0b01/0b10 = check/call, 0b11 = bet/raise
    let action = out & 0b11;
    let bet_bits = (out >> 2) & 0x3FF;
    let next_attn = out >> 31;

    // Branchless bet calculation to keep the pipeline full
    let is_raise = ((action == 0b11) as u64).wrapping_neg();
    let bet_amt = (bet_bits.count_ones() as u64).min(my_chips) & is_raise;
    let new_chips = my_chips - bet_amt;
    let new_bet = my_bet + bet_amt as u32;

    (action, new_chips, new_bet, next_attn)
}

#[inline(always)]
fn play_single_hand(
    player_net: &mut NueralNet,
    enemy_net: &mut NueralNet,
    flop0: u16,
    flop1: u16,
    flop2: u16,
    turn: u16,
    river: u16,
    hole0: u16,
    hole1: u16,
    enemy_hole0: u16,
    enemy_hole1: u16,
    stats: &mut MatchStats,
) -> (i64, i64) {
    let mut player_chips = 64_u64;
    let mut enemy_chips = 64_u64;
    let mut player_bet = 1_u32;
    let mut enemy_bet = 1_u32;
    let mut player_attn = 0_u64;
    let mut enemy_attn = 0_u64;

    let player_rank = hand_rank_eval(flop0, flop1, flop2, hole0, hole1) as u64;
    let enemy_rank = hand_rank_eval(flop0, flop1, flop2, enemy_hole0, enemy_hole1) as u64;

    let p_hole_raw = (hole0 as u64) | ((hole1 as u64) << 16);
    let e_hole_raw = (enemy_hole0 as u64) | ((enemy_hole1 as u64) << 16);
    let flop_base = (flop0 as u64) | ((flop1 as u64) << 16) | ((flop2 as u64) << 32);

    let mut player_folded = false;
    let mut enemy_folded = false;

    for stage in 0..4_u64 {
        let (flop_stage, p_hole, e_hole, turn_river) = match stage {
            0 => (0, p_hole_raw, e_hole_raw, 0),
            1 => (
                flop_base | ((RoundStage::Flop as u64) << 48),
                p_hole_raw | (player_rank << 32),
                e_hole_raw | (enemy_rank << 32),
                0,
            ),
            2 => (
                flop_base | ((RoundStage::Turn as u64) << 48),
                p_hole_raw | (player_rank << 32),
                e_hole_raw | (enemy_rank << 32),
                turn as u64,
            ),
            _ => (
                flop_base | ((RoundStage::River as u64) << 48),
                p_hole_raw | (player_rank << 32),
                e_hole_raw | (enemy_rank << 32),
                (turn as u64) | ((river as u64) << 16),
            ),
        };

        let (e_act, e_c, e_b, e_a) = step_agent(
            enemy_net,
            enemy_chips,
            player_chips,
            enemy_bet,
            player_bet,
            flop_stage,
            e_hole,
            turn_river,
            enemy_attn,
        );
        enemy_chips = e_c;
        enemy_bet = e_b;
        enemy_attn = e_a;

        let (p_act, p_c, p_b, p_a) = step_agent(
            player_net,
            player_chips,
            enemy_chips,
            player_bet,
            enemy_bet,
            flop_stage,
            p_hole,
            turn_river,
            player_attn,
        );
        player_chips = p_c;
        player_bet = p_b;
        player_attn = p_a;

        if e_act == 0b00 {
            enemy_folded = true;
            break;
        }
        if p_act == 0b00 {
            player_folded = true;
            break;
        }
    }

    let pot = (player_bet + enemy_bet) as i64;
    stats.total_pot += pot as u64;

    if enemy_folded {
        stats.folds += 1;
        stats.player_wins += 1;
        (enemy_bet as i64, -(enemy_bet as i64))
    } else if player_folded {
        stats.folds += 1;
        stats.enemy_wins += 1;
        (-(player_bet as i64), player_bet as i64)
    } else {
        stats.showdowns += 1;
        let e_total =
            best_set_of_seven_cards(flop0, flop1, flop2, enemy_hole0, enemy_hole1, turn, river);
        let p_total = best_set_of_seven_cards(flop0, flop1, flop2, hole0, hole1, turn, river);

        if p_total > e_total {
            stats.player_wins += 1;
            (enemy_bet as i64, -(enemy_bet as i64))
        } else if e_total > p_total {
            stats.enemy_wins += 1;
            (-(player_bet as i64), player_bet as i64)
        } else {
            (0, 0)
        }
    }
}

#[inline(always)]
pub fn play_match_in_place(
    player_net: &mut NueralNet,
    enemy_net: &mut NueralNet,
    prng_state: &mut u64,
) -> (MatchStats, bool) {
    let mut stats = MatchStats::default();
    const DUPLICATE_PAIRS: usize = 2048;

    for _ in 0..DUPLICATE_PAIRS {
        let pre_seed = splitmix64(prng_state);
        let seed = ((pre_seed & 0b1111_1).saturating_sub(12)) as usize;

        let enemy_hole0: u16 = DECK[seed ^ 7];
        let enemy_hole1: u16 = DECK[seed ^ 32];
        let flop0: u16 = DECK[seed ^ 22];
        let flop1: u16 = DECK[seed ^ 27];
        let flop2: u16 = DECK[seed ^ 12];
        let turn: u16 = DECK[seed ^ 4];
        let river: u16 = DECK[seed ^ 30];
        let hole0: u16 = DECK[seed ^ 17];
        let hole1: u16 = DECK[seed ^ 2];

        // Leg 1: normal seats
        let (p1, e1) = play_single_hand(
            player_net,
            enemy_net,
            flop0,
            flop1,
            flop2,
            turn,
            river,
            hole0,
            hole1,
            enemy_hole0,
            enemy_hole1,
            &mut stats,
        );
        stats.player_rating += p1;
        stats.enemy_rating += e1;

        // Leg 2: swapped hole cards on the exact same board
        let (p2, e2) = play_single_hand(
            player_net,
            enemy_net,
            flop0,
            flop1,
            flop2,
            turn,
            river,
            enemy_hole0,
            enemy_hole1,
            hole0,
            hole1,
            &mut stats,
        );
        stats.player_rating += p2;
        stats.enemy_rating += e2;
    }

    let player_won = stats.player_rating >= stats.enemy_rating;
    (stats, player_won)
}

#[inline(always)]
pub fn select_winner(
    mut player_net: Box<NueralNet>,
    mut enemy_net: Box<NueralNet>,
) -> (Box<NueralNet>, MatchStats, bool) {
    let mut prng_state: u64 = random();
    let (stats, player_won) = play_match_in_place(&mut player_net, &mut enemy_net, &mut prng_state);
    if player_won {
        (player_net, stats, true)
    } else {
        (enemy_net, stats, false)
    }
}

/// Cache-line aligned per-thread slot to eliminate false sharing between worker threads.
#[repr(align(64))]
struct WorkerResult {
    b_stats: MatchStats,
    p_stats: MatchStats,
    champ_kept: bool,
    margin: i64,
    winner: Option<Box<NueralNet>>,
}

struct SharedState {
    champ: Box<NueralNet>,
    mut_rate: u64,
    base_seed: u64,
    results: Vec<Mutex<WorkerResult>>,
}

pub fn run_worker() {
    println!("\nRunning Worker...");
    let champion_path = Path::new("../champions/ternary_ultronic.bin");
    if let Some(parent) = champion_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let net: Box<NueralNet> = match NueralNet::load(champion_path) {
        Ok(loaded) => loaded,
        Err(_) => Box::new(NueralNet::new(random())),
    };

    let num_threads: usize = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    println!(
        "Loaded champion from {:?} | persistent threads: {}",
        champion_path, num_threads
    );

    let shared = Arc::new(Mutex::new(SharedState {
        champ: net.clone(),
        mut_rate: 2,
        base_seed: random(),
        results: (0..num_threads)
            .map(|_| {
                Mutex::new(WorkerResult {
                    b_stats: MatchStats::default(),
                    p_stats: MatchStats::default(),
                    champ_kept: true,
                    margin: i64::MIN,
                    winner: None,
                })
            })
            .collect(),
    }));

    let start_barrier = Arc::new(Barrier::new(num_threads + 1));
    let done_barrier = Arc::new(Barrier::new(num_threads + 1));

    std::thread::scope(|s| {
        for tid in 0..num_threads {
            let shared = Arc::clone(&shared);
            let start_barrier = Arc::clone(&start_barrier);
            let done_barrier = Arc::clone(&done_barrier);

            s.spawn(move || {
                let mut local_champ = shared.lock().unwrap().champ.clone();
                let mut cand_a = local_champ.clone();
                let mut cand_b = local_champ.clone();
                let mut prng_state: u64 =
                    random::<u64>() ^ ((tid as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));

                loop {
                    start_barrier.wait();

                    let (mut_rate, base_seed) = {
                        let guard = shared.lock().unwrap();
                        *local_champ = *guard.champ.clone();
                        (guard.mut_rate, guard.base_seed)
                    };

                    // Mutate 2 candidates per thread
                    *cand_a = *local_champ;
                    *cand_b = *local_champ;

                    let seed_a = splitmix64(&mut (base_seed ^ (tid as u64)));
                    let seed_b = splitmix64(&mut (base_seed ^ ((tid + num_threads) as u64)));

                    let rate_a = if tid == 0 {
                        mut_rate.max(1)
                    } else {
                        mut_rate + (tid as u64 & 3)
                    };
                    let rate_b = mut_rate + (((tid + num_threads) as u64) & 3);

                    cand_a.full_mutate(seed_a, rate_a);
                    cand_b.full_mutate(seed_b, rate_b);

                    // 1) Bracket match
                    let (b_stats, a_won) =
                        play_match_in_place(&mut cand_a, &mut cand_b, &mut prng_state);

                    let challenger = if a_won { &mut cand_a } else { &mut cand_b };

                    // 2) Champion gauntlet match
                    let (p_stats, champ_kept) =
                        play_match_in_place(&mut local_champ, challenger, &mut prng_state);

                    let margin = p_stats.enemy_rating - p_stats.player_rating;

                    {
                        let shared_lock = shared.lock().unwrap();
                        let mut slot = shared_lock.results[tid].lock().unwrap();
                        slot.b_stats = b_stats;
                        slot.p_stats = p_stats;
                        slot.champ_kept = champ_kept;
                        slot.margin = margin;
                        if !champ_kept {
                            slot.winner = Some(challenger.clone());
                        } else {
                            slot.winner = None;
                        }
                    }

                    done_barrier.wait();
                }
            });
        }

        // Coordinator loop
        let mut generation: u64 = 0;
        let mut stale_gens: u64 = 0;
        let mut prng_state: u64 = random();
        let probe_inputs = pack_inputs(64, 64, 4, 4, 0, 0x000A_000E, 0);

        loop {
            generation += 1;
            let gen_start = Instant::now();

            let mut_rate = if stale_gens >= 20 {
                16
            } else if stale_gens >= 10 {
                8
            } else if stale_gens >= 4 {
                4
            } else {
                2
            };

            {
                let mut guard = shared.lock().unwrap();
                guard.mut_rate = mut_rate;
                guard.base_seed = splitmix64(&mut prng_state);
            }

            // Release all workers simultaneously
            start_barrier.wait();
            // Wait for all workers to finish BOTH bracket + gauntlet matches
            done_barrier.wait();

            let mut dethroned = 0_u32;
            let mut total_folds = 0_u32;
            let mut total_showdowns = 0_u32;
            let mut total_pot = 0_u64;
            let mut total_matches = 0_u64;
            let mut best_margin = i64::MIN;
            let mut new_champ: Option<Box<NueralNet>> = None;

            {
                let guard = shared.lock().unwrap();
                for slot_mutex in &guard.results {
                    let mut slot = slot_mutex.lock().unwrap();
                    total_folds += slot.b_stats.folds + slot.p_stats.folds;
                    total_showdowns += slot.b_stats.showdowns + slot.p_stats.showdowns;
                    total_pot += slot.b_stats.total_pot + slot.p_stats.total_pot;
                    total_matches += 2;

                    if slot.margin > best_margin {
                        best_margin = slot.margin;
                    }
                    if !slot.champ_kept {
                        dethroned += 1;
                        if slot.margin == best_margin {
                            new_champ = slot.winner.take();
                        }
                    }
                }
            }

            if let Some(winner) = new_champ {
                shared.lock().unwrap().champ = winner;
                stale_gens = 0;
            } else {
                stale_gens += 1;
            }

            let elapsed = gen_start.elapsed().as_secs_f64();
            let total_hands = total_matches * 4096;
            let hands_per_sec = (total_hands as f64 / elapsed.max(1e-6)) as u64;
            let avg_pot = total_pot as f64 / total_hands.max(1) as f64;
            let fold_pct = (total_folds as f64 / total_hands.max(1) as f64) * 100.0;
            let show_pct = (total_showdowns as f64 / total_hands.max(1) as f64) * 100.0;

            let probe_out = {
                let mut guard = shared.lock().unwrap();
                guard.champ.full_forward(probe_inputs)
            };

            println!(
                "[GEN {:05}] {:.2}s | {} hands/s | mut:{} dethroned:{} stale:{} | margin:{:+} | avg_pot:{:.1} | fold:{:.1}% show:{:.1}% | probe:{:064b}",
                generation,
                elapsed,
                hands_per_sec,
                mut_rate,
                dethroned,
                stale_gens,
                best_margin,
                avg_pot,
                fold_pct,
                show_pct,
                probe_out
            );

            if generation % 100 == 0 {
                let guard = shared.lock().unwrap();
                if let Err(err) = guard.champ.save(champion_path) {
                    eprintln!("Failed to save champion: {err}");
                } else {
                    println!("[Champion saved to {:?}]", champion_path);
                }
            }

            const MANAGER_ADDR: &str = "192.168.0.75:7878";

            if dethroned > 0 && generation % 5 == 0 {
                let guard = shared.lock().unwrap();
                if let Err(err) = guard.champ.send_tcp(MANAGER_ADDR) {
                    eprintln!("[WORKER] send_tcp failed: {err}");
                }
            }
        }
    });
}
