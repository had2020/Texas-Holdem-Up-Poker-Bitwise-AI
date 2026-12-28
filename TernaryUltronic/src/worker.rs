use crate::eval::*;
use crate::helpers::*;
use crate::nnet::*;
use krak_net_ml::prng_helpers::splitmix64;
use rand::random;
use std::path::Path;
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
    let shift = 64_u64.wrapping_sub(clamped);
    if clamped == 0 { 0 } else { u64::MAX >> shift }
}

#[inline(always)]
fn to_thermometer_u32(val: u32) -> u32 {
    let clamped = val.min(32);
    let shift = 32_u32.wrapping_sub(clamped);
    if clamped == 0 { 0 } else { u32::MAX >> shift }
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

    let mut new_chips = my_chips;
    let mut new_bet = my_bet;

    if action == 0b11 && my_chips > 0 {
        let bet_amt = (bet_bits.count_ones() as u64).min(my_chips);
        new_chips -= bet_amt;
        new_bet += bet_amt as u32;
    }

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
    let mut player_bet = 1_u32; // small ante forces decisions to matter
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
pub fn select_winner(
    mut player_net: Box<NueralNet>,
    mut enemy_net: Box<NueralNet>,
) -> (Box<NueralNet>, MatchStats, bool) {
    let mut stats = MatchStats::default();
    let mut prng_state: u64 = random();

    // 2048 duplicate pairs = 4096 hands total per match
    const DUPLICATE_PAIRS: usize = 2048;

    for _ in 0..DUPLICATE_PAIRS {
        let pre_seed = splitmix64(&mut prng_state);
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
            &mut player_net,
            &mut enemy_net,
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

        // Leg 2: swapped hole cards on the exact same board (cancels card luck)
        let (p2, e2) = play_single_hand(
            &mut player_net,
            &mut enemy_net,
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
    if player_won {
        (player_net, stats, true)
    } else {
        (enemy_net, stats, false)
    }
}

pub fn run_worker() {
    println!("\nRunning Worker...");
    let champion_path = Path::new("../champions/ternary_ultronic.bin");
    if let Some(parent) = champion_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut net: Box<NueralNet> = match NueralNet::load(champion_path) {
        Ok(loaded) => loaded,
        Err(_) => Box::new(NueralNet::new(random())),
    };

    let num_threads: usize = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    println!(
        "Loaded champion from {:?} | threads: {}",
        champion_path, num_threads
    );

    let mut champions: Vec<Box<NueralNet>> = Vec::with_capacity(num_threads * 2);
    let mut prng_state: u64 = random();
    let mut generation: u64 = 0;
    let mut stale_gens: u64 = 0;

    let probe_inputs = pack_inputs(64, 64, 4, 4, 0, 0x000A_000E, 0);

    loop {
        generation += 1;
        let gen_start = Instant::now();

        // Adaptive mutation: widen search when stuck in a plateau
        let mut_rate = if stale_gens >= 20 {
            16
        } else if stale_gens >= 10 {
            8
        } else if stale_gens >= 4 {
            4
        } else {
            2
        };

        champions.clear();
        for i in 0..num_threads {
            let mut candidate = net.clone();
            let seed = splitmix64(&mut prng_state) ^ (i as u64);
            // Vary mutation across the pool so some explore far and some refine
            let rate = if i == 0 {
                mut_rate.max(1)
            } else {
                mut_rate + (i as u64 & 3)
            };
            candidate.full_mutate(seed, rate);
            champions.push(candidate);
        }

        let bracket_results: Vec<(Box<NueralNet>, MatchStats)> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(num_threads);
            let mut iter = champions.drain(..);
            while let (Some(p), Some(e)) = (iter.next(), iter.next()) {
                handles.push(s.spawn(move || {
                    let (winner, stats, _) = select_winner(p, e);
                    (winner, stats)
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

        let mut round_champ = net;
        let mut dethroned = 0_u32;
        let mut total_folds = 0_u32;
        let mut total_showdowns = 0_u32;
        let mut total_pot = 0_u64;
        let mut total_matches = 0_u64;
        let mut best_margin = i64::MIN;

        for (challenger, b_stats) in bracket_results {
            total_folds += b_stats.folds;
            total_showdowns += b_stats.showdowns;
            total_pot += b_stats.total_pot;
            total_matches += 1;

            let (winner, p_stats, champ_kept) = select_winner(round_champ, challenger);
            total_folds += p_stats.folds;
            total_showdowns += p_stats.showdowns;
            total_pot += p_stats.total_pot;
            total_matches += 1;

            let margin = p_stats.enemy_rating - p_stats.player_rating;
            if margin > best_margin {
                best_margin = margin;
            }
            if !champ_kept {
                dethroned += 1;
            }
            round_champ = winner;
        }

        if dethroned > 0 {
            stale_gens = 0;
        } else {
            stale_gens += 1;
        }

        net = round_champ;
        let elapsed = gen_start.elapsed().as_secs_f64();
        let total_hands = total_matches * 4096;
        let hands_per_sec = (total_hands as f64 / elapsed.max(1e-6)) as u64;
        let avg_pot = total_pot as f64 / total_hands.max(1) as f64;
        let fold_pct = (total_folds as f64 / total_hands.max(1) as f64) * 100.0;
        let show_pct = (total_showdowns as f64 / total_hands.max(1) as f64) * 100.0;
        let probe_out = net.full_forward(probe_inputs);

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
            if let Err(err) = net.save(champion_path) {
                eprintln!("Failed to save champion: {err}");
            } else {
                println!("[Champion saved to {:?}]", champion_path);
            }
        }

        const MANAGER_ADDR: &str = "192.168.0.75:7878";

        if dethroned > 0 && generation % 5 == 0 {
            if let Err(err) = net.send_tcp(MANAGER_ADDR) {
                eprintln!("[WORKER] send_tcp failed: {err}");
            }
        }
    }
}
