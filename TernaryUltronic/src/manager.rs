use crate::nnet::*;
use crate::worker::select_winner;
use krak_net_ml::fs_net_helpers::get_lan_ip;
use krak_net_ml::prng_helpers::splitmix64;
use krak_net_ml::ternary_ml::TrinarizedSpikingLayer;
use krak_net_ml::ternary_tessellation::ChunkXorDelta;
use rand::random;
use std::path::Path;
use std::time::Instant;

const LISTEN_PORT: u16 = 7878;
const ELITE_POOL_SIZE: usize = 6;

/// Computes a branchless `ChunkXorDelta` that splices selected bits from `donor` into `base`,
/// preserving valid ternary encoding (never leaving `(1, 1)`).
#[inline(always)]
fn build_splice_delta(
    neuron: usize,
    chunk: usize,
    base_w: (u64, u64),
    donor_w: (u64, u64),
    mask: u64,
) -> ChunkXorDelta {
    let new_p = (base_w.0 & !mask) | (donor_w.0 & mask);
    let new_n = (base_w.1 & !mask) | (donor_w.1 & mask);

    // Branchless repair in case either side had an invalid (1, 1) encoding
    let invalid = new_p & new_n;
    let clean_p = new_p & !invalid;
    let clean_n = new_n & !invalid;

    ChunkXorDelta {
        neuron,
        chunk,
        pos_xor: base_w.0 ^ clean_p,
        neg_xor: base_w.1 ^ clean_n,
    }
}

#[inline]
fn tessellate_layer<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize>(
    target: &mut TrinarizedSpikingLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>,
    donor: &TrinarizedSpikingLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>,
    splice_rate_u8: u8,
    full_tile: bool,
    rng: &mut u64,
) -> usize {
    let mut spliced = 0usize;

    for neuron in 0..OUT_NEURONS {
        for chunk in 0..IN_CHUNKS {
            let bw = target.weights[neuron][chunk];
            let dw = donor.weights[neuron][chunk];

            if bw == dw {
                continue;
            }

            let roll = splitmix64(rng);
            if (roll & 0xFF) as u8 >= splice_rate_u8 {
                continue;
            }

            let mask = if full_tile { u64::MAX } else { splitmix64(rng) };
            let delta = build_splice_delta(neuron, chunk, bw, dw, mask);

            if delta.pos_xor != 0 || delta.neg_xor != 0 {
                target.xor_toggle_delta(delta);
                spliced += 1;
            }
        }

        if ((splitmix64(rng) & 0xFF) as u8) < (splice_rate_u8 / 2) {
            let t_b = target.thresholds[neuron];
            let t_d = donor.thresholds[neuron];
            target.thresholds[neuron] = t_b + ((t_d - t_b) / 2);
        }
    }

    spliced
}

/// Bitmask selects which layers (l0..l5 = bits 0..5) participate in the splice.
fn tessellate_merge_masked(
    base: &NueralNet,
    donor: &NueralNet,
    splice_rate_u8: u8,
    layer_mask: u8,
    full_tile: bool,
    rng: &mut u64,
) -> (Box<NueralNet>, usize) {
    let mut hybrid = Box::new(*base);
    let mut spliced = 0usize;

    if (layer_mask & (1 << 0)) != 0 {
        spliced += tessellate_layer(&mut hybrid.l0, &donor.l0, splice_rate_u8, full_tile, rng);
    }
    if (layer_mask & (1 << 1)) != 0 {
        spliced += tessellate_layer(&mut hybrid.l1, &donor.l1, splice_rate_u8, full_tile, rng);
    }
    if (layer_mask & (1 << 2)) != 0 {
        spliced += tessellate_layer(&mut hybrid.l2, &donor.l2, splice_rate_u8, full_tile, rng);
    }
    if (layer_mask & (1 << 3)) != 0 {
        spliced += tessellate_layer(&mut hybrid.l3, &donor.l3, splice_rate_u8, full_tile, rng);
    }
    if (layer_mask & (1 << 4)) != 0 {
        spliced += tessellate_layer(&mut hybrid.l4, &donor.l4, splice_rate_u8, full_tile, rng);
    }
    if (layer_mask & (1 << 5)) != 0 {
        spliced += tessellate_layer(&mut hybrid.l5, &donor.l5, splice_rate_u8, full_tile, rng);
    }

    (hybrid, spliced)
}

#[derive(Copy, Clone)]
struct MergeRecipe {
    name: &'static str,
    rate_u8: u8,
    layer_mask: u8,
    full_tile: bool,
    reverse: bool,
    polish_mut: u64,
}

const MERGE_RECIPES: &[MergeRecipe] = &[
    // Fine -> aggressive uniform random-mask tessellations
    MergeRecipe {
        name: "u6%",
        rate_u8: 16,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: false,
        polish_mut: 0,
    },
    MergeRecipe {
        name: "u12%",
        rate_u8: 32,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: false,
        polish_mut: 0,
    },
    MergeRecipe {
        name: "u19%",
        rate_u8: 48,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: false,
        polish_mut: 0,
    },
    MergeRecipe {
        name: "u37%",
        rate_u8: 96,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: false,
        polish_mut: 0,
    },
    MergeRecipe {
        name: "u50%",
        rate_u8: 128,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: false,
        polish_mut: 0,
    },
    // Whole 64-synapse chunk transplants (preserves local weight correlations)
    MergeRecipe {
        name: "tile19%",
        rate_u8: 48,
        layer_mask: 0b11_1111,
        full_tile: true,
        reverse: false,
        polish_mut: 0,
    },
    // Layer-group splices (swap perception or policy independently)
    MergeRecipe {
        name: "early",
        rate_u8: 96,
        layer_mask: 0b00_0111,
        full_tile: true,
        reverse: false,
        polish_mut: 0,
    },
    MergeRecipe {
        name: "late",
        rate_u8: 96,
        layer_mask: 0b11_1000,
        full_tile: true,
        reverse: false,
        polish_mut: 0,
    },
    // Reverse direction (donor as base, stronger as patch)
    MergeRecipe {
        name: "rev25%",
        rate_u8: 64,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: true,
        polish_mut: 0,
    },
    // Slight post-merge mutation polish to escape +0 ties
    MergeRecipe {
        name: "pol2",
        rate_u8: 48,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: false,
        polish_mut: 2,
    },
    MergeRecipe {
        name: "pol4",
        rate_u8: 64,
        layer_mask: 0b11_1111,
        full_tile: true,
        reverse: false,
        polish_mut: 4,
    },
    MergeRecipe {
        name: "rev_pol",
        rate_u8: 64,
        layer_mask: 0b11_1111,
        full_tile: false,
        reverse: true,
        polish_mut: 2,
    },
];

struct EliteEntry {
    net: Box<NueralNet>,
    vs_base: i64,
}

/// Evaluates all `MERGE_RECIPES` in parallel against `defender` and returns the best hybrid
/// that beat `defender` (if any), along with its recipe name, chunks spliced, and margin.
fn search_best_merge(
    defender: &NueralNet,
    base: &NueralNet,
    donor: &NueralNet,
    base_seed: u64,
) -> (Option<(Box<NueralNet>, &'static str, usize, i64)>, i64) {
    let results: Vec<(Option<Box<NueralNet>>, &'static str, usize, i64)> =
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(MERGE_RECIPES.len());
            for (idx, &recipe) in MERGE_RECIPES.iter().enumerate() {
                handles.push(s.spawn(move || {
                    let mut rng = base_seed ^ ((idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    let (mut hybrid, spliced) = if recipe.reverse {
                        tessellate_merge_masked(
                            donor,
                            base,
                            recipe.rate_u8,
                            recipe.layer_mask,
                            recipe.full_tile,
                            &mut rng,
                        )
                    } else {
                        tessellate_merge_masked(
                            base,
                            donor,
                            recipe.rate_u8,
                            recipe.layer_mask,
                            recipe.full_tile,
                            &mut rng,
                        )
                    };

                    if recipe.polish_mut > 0 {
                        let pseed = splitmix64(&mut rng);
                        hybrid.full_mutate(pseed, recipe.polish_mut);
                    }

                    // If nothing actually changed, skip the expensive match
                    if spliced == 0 && recipe.polish_mut == 0 {
                        return (None, recipe.name, 0, i64::MIN);
                    }

                    let (winner, stats, def_kept) = select_winner(Box::new(*defender), hybrid);
                    let margin = stats.enemy_rating - stats.player_rating;

                    if !def_kept {
                        (Some(winner), recipe.name, spliced, margin)
                    } else {
                        (None, recipe.name, spliced, margin)
                    }
                }));
            }

            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

    let mut best_margin = i64::MIN;
    let mut best_winner: Option<(Box<NueralNet>, &'static str, usize, i64)> = None;

    for (opt_net, name, spliced, margin) in results {
        if margin > best_margin {
            best_margin = margin;
        }
        if let Some(net) = opt_net {
            let take = match &best_winner {
                None => true,
                Some((_, _, _, prev_m)) => margin > *prev_m,
            };
            if take {
                best_winner = Some((net, name, spliced, margin));
            }
        }
    }

    (best_winner, best_margin)
}

pub fn run_manager() {
    let device_ip: String = get_lan_ip()
        .expect("Failed to get LAN device IP!")
        .to_string();
    let bind_addr = format!("0.0.0.0:{}", LISTEN_PORT);

    let champion_path = Path::new("../champions/ternary_ultronic.bin");
    if let Some(parent) = champion_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut global_champ: Box<NueralNet> = match NueralNet::load(champion_path) {
        Ok(loaded) => loaded,
        Err(_) => {
            let fresh = Box::new(NueralNet::new(random()));
            let _ = fresh.save(champion_path);
            fresh
        }
    };

    // Frozen startup snapshot to measure true forward progress
    let baseline_champ: Box<NueralNet> = global_champ.clone();

    // Small pool of strong/diverse nets so rare arrivals can still cross-pollinate later
    let mut elite_pool: Vec<EliteEntry> = Vec::with_capacity(ELITE_POOL_SIZE);

    println!("\n=== TernaryUltronic Cluster Manager (Parallel Multi-Merge + Elite Pool) ===");
    println!("LAN IP     : {}", device_ip);
    println!(
        "Listening  : {} (use Tailscale IP or LAN IP on workers)",
        bind_addr
    );
    println!(
        "Champion   : {:?} | Recipes: {} | Pool: {}\n",
        champion_path,
        MERGE_RECIPES.len(),
        ELITE_POOL_SIZE
    );

    let mut received: u64 = 0;
    let mut accepted: u64 = 0;
    let mut merged: u64 = 0;
    let mut prng_state: u64 = random();
    let start_time = Instant::now();

    loop {
        match NueralNet::recv_tcp(&bind_addr) {
            Ok(challenger) => {
                received += 1;
                let uptime = start_time.elapsed().as_secs();

                // 1. Direct head-to-head match against current global champion
                let (h2h_winner, h2h_stats, champ_kept) =
                    select_winner(global_champ.clone(), challenger.clone());
                let h2h_margin = h2h_stats.enemy_rating - h2h_stats.player_rating;

                let (base, donor) = if champ_kept {
                    (&*global_champ, &*challenger)
                } else {
                    (&*challenger, &*global_champ)
                };

                // 2. Parallel multi-recipe tessellation search against the h2h winner
                let merge_seed = splitmix64(&mut prng_state);
                let (mut best_merge, mut best_hyb_margin) =
                    search_best_merge(&h2h_winner, base, donor, merge_seed);

                // 3. If merging with global_champ failed, also try merging challenger with the
                //    strongest elite in the pool (keeps rare arrivals useful)
                if best_merge.is_none() && !elite_pool.is_empty() {
                    let elite_seed = splitmix64(&mut prng_state);
                    let (elite_merge, elite_margin) =
                        search_best_merge(&h2h_winner, &elite_pool[0].net, &challenger, elite_seed);
                    if elite_margin > best_hyb_margin {
                        best_hyb_margin = elite_margin;
                    }
                    if elite_merge.is_some() {
                        best_merge = elite_merge;
                    }
                }

                let mut updated = false;
                let status = if let Some((merged_net, recipe_name, spliced, m_margin)) = best_merge
                {
                    merged += 1;
                    accepted += 1;
                    updated = true;
                    global_champ = merged_net;
                    format!(
                        "MERGED[{}] ({} chunks, h2h:{:+}, hyb:{:+})",
                        recipe_name, spliced, h2h_margin, m_margin
                    )
                } else if !champ_kept {
                    accepted += 1;
                    updated = true;
                    global_champ = h2h_winner;
                    format!(
                        "ACCEPTED (h2h:{:+}, best_hyb:{:+})",
                        h2h_margin, best_hyb_margin
                    )
                } else {
                    format!(
                        "rejected (h2h:{:+}, best_hyb:{:+})",
                        h2h_margin, best_hyb_margin
                    )
                };

                // 4. Maintain Elite Pool (score challenger against frozen baseline)
                let (_, c_base_stats, _) =
                    select_winner(baseline_champ.clone(), challenger.clone());
                let c_vs_base = c_base_stats.enemy_rating - c_base_stats.player_rating;

                if elite_pool.len() < ELITE_POOL_SIZE {
                    elite_pool.push(EliteEntry {
                        net: challenger,
                        vs_base: c_vs_base,
                    });
                    elite_pool.sort_by(|a, b| b.vs_base.cmp(&a.vs_base));
                } else if let Some(worst) = elite_pool.last() {
                    if c_vs_base >= worst.vs_base {
                        elite_pool.pop();
                        elite_pool.push(EliteEntry {
                            net: challenger,
                            vs_base: c_vs_base,
                        });
                        elite_pool.sort_by(|a, b| b.vs_base.cmp(&a.vs_base));
                    }
                }

                let fold_pct = (h2h_stats.folds as f64 / 4096.0) * 100.0;

                if updated {
                    if let Err(err) = global_champ.save(champion_path) {
                        eprintln!("[MGR] Failed to save global champion: {err}");
                    }

                    let (_, base_stats, _) =
                        select_winner(baseline_champ.clone(), global_champ.clone());
                    let vs_base = base_stats.enemy_rating - base_stats.player_rating;

                    println!(
                        "[MGR {:04}s] #{} {} | acc:{}/{} merged:{} pool:{} | vs_base:{:+} | fold:{:.1}%",
                        uptime,
                        received,
                        status,
                        accepted,
                        received,
                        merged,
                        elite_pool.len(),
                        vs_base,
                        fold_pct
                    );
                } else {
                    println!(
                        "[MGR {:04}s] #{} {} | acc:{}/{} merged:{} pool:{} | c_base:{:+} | fold:{:.1}%",
                        uptime,
                        received,
                        status,
                        accepted,
                        received,
                        merged,
                        elite_pool.len(),
                        c_vs_base,
                        fold_pct
                    );
                }
            }
            Err(err) => {
                eprintln!("[MGR] recv_tcp error: {err}");
            }
        }
    }
}
