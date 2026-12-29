# BitwiseUltronic

> *"I show no mercy to the mechanically unaligned!"*

**BitwiseUltronic** (formerly *Kuhn Tronic*) is a zero-dependency, integer-only, mechanically sympathetic **Texas Hold'em Poker AI** written from scratch in **Rust**. Originally built as a 4-layer bit-packed Binarized Neural Network (BNN) and trained via evolutionary weight mutation across a homemade cluster computer, it evolved into a **77 KiB** powerhouse capable of executing **8,960 branchless `u64` XNOR-POPCNT operations** per forward pass

https://docs.google.com/presentation/d/1WSM6phIGLymuCSovd0HQC6Dnlah8J4lFPRVQPv0r5Cs/edit?usp=sharing

---

## Latest News: SDSU AI Club Showcase & Ternary Ultronic Update

Built for the **SDSU AI Club (Fall 2026)**, **BitwiseUltronic** has been pushing the boundaries of low-level poker AI alongside the latest news surrounding the **Ternary Ultronic Bitwise Texas Hold'em Poker AI** architecture:
* **Architecture:** 77 KiB, 4-layer bit-packed network (`320 → 512 → 512 → 256 → 64`)
* **Scale:** 1,344 neurons | 573,440 binary weights
* **Compute:** 8,960 branchless `u64` XNOR-POPCNT ops per forward pass
* **Training Volume:** **1.05+ Trillion Games** and **2.10+ Trillion Candidates** evaluated[cite: 1, 4]

### Tournament Highlights (Chipzen.ai)
* **Daily Upload Bracket II (2026-11-29):** **1st Place Champion** (`2-0`, `+20,000` chips) — Defeated `Yezi1` in the Semifinals and `PluriBot` (`11-6` over 17 hands) in the Finals.
* **Live Browser Demo:** Because the model is only 77 KiB, the forward pass and weights were transpiled to JavaScript so you can play BitwiseUltronic directly in your browser via static HTML/CSS/JS (*note: rotate your phone to landscape mode for mobile*).[cite: 1, 10]

---

## Architecture & Forward Pass

Instead of floating-point matrix multiplications and costly activation functions like ReLU or Sigmoid, BitwiseUltronic packs weights and activations into `u64` chunks and computes layer outputs using bitwise **XNOR** (`!(a ^ b)`) followed by hardware **POPCNT** (`.count_ones()`), thresholding the sum into a single fired bit[cite: 4, 7].

```rust
#[repr(C, align(64))]
pub struct ForwardLayer<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize> {
    pub weights: [[u64; IN_CHUNKS]; OUT_NEURONS],
    pub thresholds: [u32; OUT_NEURONS],
}

pub struct NeuralNet {
    pub l0: BinarizedLayer<5, 512, 8>, // 320 bits in  -> 512 neurons (8 u64 chunks) out
    pub l1: BinarizedLayer<8, 512, 8>, // 512 bits in  -> 512 neurons (8 u64 chunks) out
    pub l2: BinarizedLayer<8, 256, 4>, // 512 bits in  -> 256 neurons (4 u64 chunks) out
    pub l3: BinarizedLayer<4, 64, 1>,  // 256 bits in  ->  64 neurons (1 u64 chunk)  out
}
```

### Unrolled ILP Forward Function
To break Read-After-Write (RAW) data dependencies and maximize Out-of-Order (OoO) execution across CPU execution ports, the inner loop unrolls into four independent accumulators (`acc0`–`acc3`):

```rust
pub fn forward(&self, inputs: &[u64; IN_CHUNKS], outputs: &mut [u64; OUT_CHUNKS]) {
    for out_c in 0..OUT_CHUNKS {
        let mut packed_out = 0u64;
        let base_n = out_c * 64;
        for bit in 0..64 {
            let n = base_n + bit;
            let w = &self.fwd.weights[n];
            let (mut acc0, mut acc1, mut acc2, mut acc3) = (0u32, 0u32, 0u32, 0u32);
            let mut c = 0;

            while c + 4 <= IN_CHUNKS {
                acc0 += (!(inputs[c]     ^ w[c])).count_ones();
                acc1 += (!(inputs[c + 1] ^ w[c + 1])).count_ones();
                acc2 += (!(inputs[c + 2] ^ w[c + 2])).count_ones();
                acc3 += (!(inputs[c + 3] ^ w[c + 3])).count_ones();
                c += 4;
            }
            while c < IN_CHUNKS {
                acc0 += (!(inputs[c] ^ w[c])).count_ones();
                c += 1;
            }

            let popcnt = (acc0 + acc1) + (acc2 + acc3);
            let fired = (popcnt >= self.fwd.thresholds[n]) as u64;
            packed_out |= fired << bit;
        }
        outputs[out_c] = packed_out;
    }
}
```

---

## Five Core Mechanical Sympathy Optimizations

Reaching **~3M+ hands/sec** and **1.05+ trillion simulated hands** without a GPU required treating the CPU microarchitecture as a first-class citizen:
1. **L1 Cache & 64-Byte Alignment:** Every hot struct and memory arena is aligned via `#[repr(C, align(64))]` to fit cleanly inside 64-byte L1 cache lines, eliminating cache-line splits, pointer chasing, and keeping the hardware prefetcher fed with linear access patterns.
2. **Eliminating Read-After-Write (RAW) Dependencies:** Splitting accumulators lets the CPU's Out-of-Order engine issue multiple XNOR-POPCNT chains in parallel across execution ports.
3. **1-Cycle Bitwise Operations:** Packing game state (pot, chips, hole cards, flop, round stage, attention masks) into `[u64; 5]` keeps data in registers and uses single-cycle bitwise ops.
4. **Branchless Programming:** Replacing `if/else` thresholds with integer casts (`(popcnt >= threshold) as u64`) avoids catastrophic branch-misprediction stalls on 50/50 poker decisions.
5. **Rust + LLVM Compile-Time Constants:** Const generics (`IN_CHUNKS`, `OUT_NEURONS`, `OUT_CHUNKS`) allow LLVM to fully unroll and linearize loops.[cite: 4]

---

## The Homemade Cluster ("Praise the Machine God")

Training was distributed across a heterogeneous home cluster—originally repurposed from a hydroponic bay used for UV-C mutagenized watercress experiments (which inspired the `select → clone → mutate` evolutionary strategy, minus the fungi)[cite: 5, 8, 9]:
* **2020 Desktop:** 5GHz, 16 cores, Hyper-Threading, AVX2 SIMD
* **HP Laptop:** 16 cores (overheating)
* **Raspberry Pi 4:** 4 cores, 4GB RAM
* **E-Waste Chromebook:** 2 cores, 4GB RAM (ran playoff matches on the top 4 winners from other nodes)
* **2014 Netbook:** 2 cores, 1GB RAM
* **Dev Node:** Coding in `vi` / Zed (Vim mode) over SSH from a Pi Zero to spare cores from the LSP[cite: 2, 5]

---

## Key ML Takeaways

* **Fitness Function Matters:** Evaluating candidates over 4,096 independent hands with resetting chip stacks and 8-bit quantized chip visibility (`0b1111_1111`) rewarded pure short-term chip extraction over long-term survival[cite: 2, 13].
* **Maniac Preflop Playstyle:** Because folding was an immediate EV leak under those rules, BitwiseUltronic converged on relentless preflop overbets—successfully bullying LLM-based bots into folding, though non-LLM floating-point bots could eventually detect the pattern[cite: 13].
* **1v1 → Multi-Table Generalization:** Despite being trained strictly for Heads-Up (1v1), BitwiseUltronic managed to hold its own and generalize surprisingly well at multi-player tables[cite: 13].

---

## Project Evolution & Dependencies

1. Hand-made floating-point NN in **C** → rewritten in **C++** → rewritten in **Rust** (initially aimed at Counterfactual Regret Minimization / CFR)[cite: 2].
2. Pivoted to a **bitwise neural network** trained with evolutionary weight mutation to match single-developer compute bandwidth[cite: 2].

**Crates (`Cargo.toml`):**
* `rand = "0.10.4"` — fast PRNG (with `splitmix64` and XORed literals)[cite: 2, 14]
* `rayon = "1.12.0"` — data-parallel multithreading[cite: 14]
* `input_method = "0.1.0"` — lightweight custom Rust input handler[cite: 14]

---

## Future Roadmap for TernaryUltronic

* Widen input/output bit-widths for higher-resolution chip count and stack tracking[.
* Redesign the fitness function to penalize exploitable overbet patterns across multi-hand tournaments
* (NOT DONE) Port the bitwise architecture to **Verilog / FPGA** to evolve strategies at electrical speeds and bypass the von Neumann bottleneck

---

## Author & Credits

**Hadrian Lazic** (`had2020`) — Rust Programmer & SDSU Computer Science Student
* Special thanks to the **SDSU AI Club** officials and community.

*Enjoyed the project? Leaving a ⭐ means the world!*
