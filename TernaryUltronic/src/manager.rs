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

/// Tessellates a percentage of disagreeing `(neuron, chunk)` tiles from `donor` into `target`
/// using XOR deltas so the caller can easily roll back if the hybrid regresses.
/// Returns the number of spliced chunks.
#[inline]
fn tessellate_layer<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize>(
    target: &mut TrinarizedSpikingLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>,
    donor: &TrinarizedSpikingLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>,
    splice_rate_u8: u8,
    rng: &mut u64,
) -> usize {
    let mut spliced = 0usize;

    for neuron in 0..OUT_NEURONS {
        for chunk in 0..IN_CHUNKS {
            let bw = target.weights[neuron][chunk];
            let dw = donor.weights[neuron][chunk];

            // Skip identical chunks immediately (no PRNG burn)
            if bw == dw {
                continue;
            }

            let roll = splitmix64(rng);
            if (roll & 0xFF) as u8 >= splice_rate_u8 {
                continue;
            }

            // Pick a contiguous tessellation mask (random half/window or full 64-synapse tile)
            let mask = splitmix64(rng);
            let delta = build_splice_delta(neuron, chunk, bw, dw, mask);

            if delta.pos_xor != 0 || delta.neg_xor != 0 {
                target.xor_toggle_delta(delta);
                spliced += 1;
            }
        }

        // Occasionally average/nudge the firing threshold toward the donor
        if ((splitmix64(rng) & 0xFF) as u8) < (splice_rate_u8 / 2) {
            let t_b = target.thresholds[neuron];
            let t_d = donor.thresholds[neuron];
            target.thresholds[neuron] = t_b + ((t_d - t_b) / 2);
        }
    }

    spliced
}

/// Builds a hybrid `NueralNet` by tessellating disagreeing chunks from `donor` into `base`.
fn tessellate_merge_net(
    base: &NueralNet,
    donor: &NueralNet,
    splice_rate_u8: u8,
    rng: &mut u64,
) -> (Box<NueralNet>, usize) {
    let mut hybrid = Box::new(*base);
    let mut spliced = 0usize;

    spliced += tessellate_layer(&mut hybrid.l0, &donor.l0, splice_rate_u8, rng);
    spliced += tessellate_layer(&mut hybrid.l1, &donor.l1, splice_rate_u8, rng);
    spliced += tessellate_layer(&mut hybrid.l2, &donor.l2, splice_rate_u8, rng);
    spliced += tessellate_layer(&mut hybrid.l3, &donor.l3, splice_rate_u8, rng);
    spliced += tessellate_layer(&mut hybrid.l4, &donor.l4, splice_rate_u8, rng);
    spliced += tessellate_layer(&mut hybrid.l5, &donor.l5, splice_rate_u8, rng);

    (hybrid, spliced)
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

    println!("\n=== TernaryUltronic Cluster Manager (Tessellation Merge) ===");
    println!("LAN IP     : {}", device_ip);
    println!(
        "Listening  : {} (use Tailscale IP or LAN IP on workers)",
        bind_addr
    );
    println!("Champion   : {:?}\n", champion_path);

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

                // 1. Direct head-to-head match on duplicate deals
                let (h2h_winner, h2h_stats, champ_kept) =
                    select_winner(global_champ.clone(), challenger.clone());
                let h2h_margin = h2h_stats.enemy_rating - h2h_stats.player_rating;

                // Pick base (stronger) and donor (weaker) for tessellation
                let (base, donor) = if champ_kept {
                    (&*global_champ, &*challenger)
                } else {
                    (&*challenger, &*global_champ)
                };

                // 2. Tessellate disagreeing (neuron, chunk) tiles from donor into base
                // 48 / 256 (~18.75% of disagreeing chunks spliced per merge)
                let (hybrid, spliced) = tessellate_merge_net(base, donor, 48, &mut prng_state);

                // 3. Test the tessellated hybrid against the direct head-to-head winner
                let (final_winner, hyb_stats, h2h_kept) = select_winner(h2h_winner.clone(), hybrid);
                let hyb_margin = hyb_stats.enemy_rating - hyb_stats.player_rating;

                let mut updated = false;
                let status = if !h2h_kept {
                    merged += 1;
                    accepted += 1;
                    updated = true;
                    global_champ = final_winner;
                    format!("MERGED ({} chunks, hyb:{:+})", spliced, hyb_margin)
                } else if !champ_kept {
                    accepted += 1;
                    updated = true;
                    global_champ = h2h_winner;
                    format!("ACCEPTED (h2h:{:+}, hyb:{:+})", h2h_margin, hyb_margin)
                } else {
                    format!("rejected (h2h:{:+}, hyb:{:+})", h2h_margin, hyb_margin)
                };

                if updated {
                    if let Err(err) = global_champ.save(champion_path) {
                        eprintln!("[MGR] Failed to save global champion: {err}");
                    }

                    let (_, base_stats, _) =
                        select_winner(baseline_champ.clone(), global_champ.clone());
                    let vs_base = base_stats.enemy_rating - base_stats.player_rating;

                    println!(
                        "[MGR {:04}s] #{} {} | acc:{}/{} merged:{} | vs_base:{:+} | fold:{:.1}%",
                        uptime,
                        received,
                        status,
                        accepted,
                        received,
                        merged,
                        vs_base,
                        (h2h_stats.folds as f64 / 4096.0) * 100.0
                    );
                } else {
                    println!(
                        "[MGR {:04}s] #{} {} | acc:{}/{} merged:{} | fold:{:.1}%",
                        uptime,
                        received,
                        status,
                        accepted,
                        received,
                        merged,
                        (h2h_stats.folds as f64 / 4096.0) * 100.0
                    );
                }
            }
            Err(err) => {
                eprintln!("[MGR] recv_tcp error: {err}");
            }
        }
    }
}
