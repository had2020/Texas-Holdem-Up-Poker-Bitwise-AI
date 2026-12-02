# BitwiseUltronic High-Throughput Bitwise Neural Network for Heads-Up Texas Hold'em

[![Language: Rust](https://img.shields.io/badge/Rust-Systems%20%2F%20Zero%20ML%20Frameworks-orange.svg)](https://www.rust-lang.org/)
[![Model Size](https://img.shields.io/badge/Footprint-77%20KiB-blue.svg)](#architecture)
[![Training Scale](https://img.shields.io/badge/Simulated%20Hands-1.05%2B%20Trillion-brightgreen.svg)](#distributed-training-cluster)
[![Chipzen.ai](https://img.shields.io/badge/Chipzen.ai-Bracket%20Champion%20(2--0)-gold.svg)](https://chipzen.ai/bots/2266d74e-6acf-48a5-b6f3-88fd499dbabb/profile)

**BitwiseUltronic** (formerly *KuhnTronic*) is a from-scratch, mechanically sympathetic **4-layer Binarized Neural Network (BNN)** written in Rust for competitive Heads-Up Texas Hold'em. Built without external ML frameworks or cloud GPUs, the entire inference engine fits inside **77 KiB**, executes **8,960 branchless 64-bit XNOR-POPCNT operations** per forward pass, and was trained via distributed evolutionary weight mutation across **1.05+ trillion simulated hands (~3M+ hands/sec)** on a custom heterogeneous home compute cluster.

* **Live Competitive Bot Profile:** [Chipzen.ai — BitwiseUltronic](https://chipzen.ai/bots/2266d74e-6acf-48a5-b6f3-88fd499dbabb/profile)
* **Technical Slide Deck (SDSU AI Club Fall 2026):** [Google Slides Presentation](https://docs.google.com/presentation/d/1pUJm0VzKzNsB6uKvy3cpBPRNbBuy45LM2h4gdqaGG7o/edit?usp=sharing)
* **Interactive Browser Demo:** Play directly against the transpiled 77 KiB model in-browser via GitHub Pages (zero backend required; landscape mode recommended on mobile).

---

## Executive Summary & Key Metrics

| Metric | Specification |
| :--- | :--- |
| **Network Topology** | 4-Layer Bit-Packed BNN (`320 → 512 → 512 → 256 → 64`) |
| **Parameters & Footprint** | 1,344 neurons · 573,440 binary weights · **77 KiB total memory** |
| **Inference Compute** | **8,960 branchless `u64` XNOR-POPCNT** ops per forward pass |
| **Simulation Throughput** | **~3M+ hands/sec** across heterogeneous CPU nodes |
| **Total Training Volume** | **1.05+ trillion simulated hands** (4,096 hands per candidate match) |
| **ML Framework Dependencies** | **Zero** (pure Rust `std`, `rayon`, `rand`, and custom `input_method`) |
| **Deployment Targets** | Multi-stage Docker container (Chipzen.ai) & static HTML/CSS/JS Web Demo |

---

## Competitive Results

BitwiseUltronic competes live on **[Chipzen.ai](https://chipzen.ai/bots/2266d74e-6acf-48a5-b6f3-88fd499dbabb/profile)**, a Dockerized competitive poker-bot platform:

* **Champion Daily Upload Bracket II (2026-11-29):** Finished **1st Place** (Single Elimination Hold'em) with a **2–0 record (+20,000 net chips)**, winning 12 hands (most in the tournament) and defeating *PluriBot* in the Final (17 hands, 11–6).
* **Zero-Shot Multi-Way Generalization:** Although trained strictly in 1v1 Heads-Up self-play, BitwiseUltronic generalized to multi-player tables on Chipzen.ai, consistently pressuring larger LLM-based bots into folding under aggressive bet sizing.

---

## Architecture

### Evolution of the Codebase
1. **Baseline Floating-Point MLP (C → C++ → Rust):** Initialized as a handwritten 5-5-1 `f64` neural network with Leaky ReLU and standard backpropagation for Kuhn Poker.
2. **Scope Pivot from CFR to Evolutionary BNN:** Originally planned to scale into Heads-Up Texas Hold'em via Counterfactual Regret Minimization (CFR). To maximize simulation throughput under solo engineering constraints, the engine was rewritten from scratch as a **discrete, integer-only Binarized Neural Network** trained via evolutionary weight mutation.

### Bit-Packed Memory Layout & Const Generics
Using compile-time const generics and explicit 64-byte alignment, the network allows LLVM to unroll and linearize inner loops while keeping weights contiguous in L1/L2 cache:

```rust
#[repr(C, align(64))]
pub struct ForwardLayer<
    const IN_CHUNKS: usize,
    const OUT_NEURONS: usize,
    const OUT_CHUNKS: usize,
> {
    pub weights: [[u64; IN_CHUNKS]; OUT_NEURONS],
    pub thresholds: [u32; OUT_NEURONS],
}

pub struct NeuralNet {
    // 320 bits (5 u64s)  -> 512 neurons (8 u64s)
    pub l0: BinarizedLayer<5, 512, 8>,
    // 512 bits (8 u64s)  -> 512 neurons (8 u64s)
    pub l1: BinarizedLayer<8, 512, 8>,
    // 512 bits (8 u64s)  -> 256 neurons (4 u64s)
    pub l2: BinarizedLayer<8, 256, 4>,
    // 256 bits (4 u64s)  -> 64 neurons  (1 u64)
    pub l3: BinarizedLayer<4, 64, 1>,
}
```

### Register-Packed 320-Bit Game State Input
The entire poker state (pots, 8-bit quantized chip stacks `0b1111_1111`, community cards, round stage, hole cards, hand rank, and attention mask) is bit-packed into **5 `u64` registers**:

```rust
let inputs: [u64; 5] = [
    enemy_pot as u64 | ((enemy_chips as u64) << 16),
    player_pot as u64 | ((player_chips as u64) << 16),
    flop0 as u64
        | ((flop1 as u64) << 16)
        | ((flop2 as u64) << 32)
        | ((RoundStage::Deal as u64) << 48),
    enemy_hole0 as u64 | ((enemy_hole1 as u64) << 16) | ((enemy_rank as u64) << 32),
    0 | ((attention_mask as u64) << 32),
];
```

---

## Mechanical Sympathy & Systems Optimizations

To reach **~3M+ simulated hands/sec** without a GPU, the simulation loop and inference engine were designed around modern CPU microarchitecture:

1. **L1 Cache Residency & 64-Byte Alignment (`#[repr(C, align(64))]`):** Aligning hot structs and memory arenas to 64-byte cache lines eliminates cache-line splits and pointer chasing, keeping the hardware linear prefetcher saturated.
2. **Instruction-Level Parallelism (ILP) & Out-of-Order (OoO) Execution:** Forward passes for both competing candidate networks are executed side-by-side. Because the two evaluations share identical instructions with zero Read-After-Write (RAW) dependencies between them, OoO execution units saturate multiple ports simultaneously.
3. **Single-Cycle Bitwise Arithmetic:** Replacing `f64` MAC operations with discrete `XNOR`, `POPCNT`, shifts, and masks reduces instruction latency, simplifies CPU decoding, and maximizes register density.
4. **Branchless Hot Loops:** Eliminating unpredictable 50/50 branches in game evaluation and neuron thresholding prevents branch misprediction pipeline flushes.
5. **Fast PRNG & Bitwise Card Dealing:** Uses `splitmix64` and XORed literal offsets (`DECK[seed ^ 7]`, `DECK[seed ^ 32]`, etc.) to reuse a single random seed per hand. *(Planned optimization: seed once per 4,096 hands and XOR with the CPU cycle counter register to cut PRNG overhead further.)*
6. **LLVM Optimization Pipeline:** Combining Rust's zero-cost abstractions with compile-time array dimensions allows `rustc`/LLVM to auto-vectorize and eliminate bounds checks.

---

## Distributed Training Cluster

Rather than relying on cloud GPU rentals, training was orchestrated across a **custom heterogeneous home compute cluster** built from repurposed consumer and edge hardware, managed over SSH and live-patched during runs:

* **Primary Compute Node:** 2020-era desktop CPU (5 GHz, 16 threads, Hyper-Threading, AVX-512)
* **Secondary Worker Nodes:** Repurposed 16-thread HP laptop, 12-thread laptop, Raspberry Pi (4 cores, 4 GB RAM), and a 2014-era netbook (2 cores, 1–2 GB RAM)
* **Tournament Aggregator Node:** 2-core, 4 GB RAM Chromebook dedicated exclusively to running cross-machine playoffs among the top 4 champions from each worker node

---

## Engineering Takeaways & Failure-Mode Analysis

Building an evolutionary AI from scratch surfaced concrete lessons in reward design, observability, and model generalization:

* **Reward Hacking & Fitness Function Design:** Candidates were evaluated over 4,096 independent hands where chip stacks reset every hand, paired with 8-bit quantized chip visibility (`0b1111_1111`). Under this policy, folding was a guaranteed EV leak and checking forfeited free chips—causing evolution to converge on a hyper-aggressive ("maniac") preflop overbetting and bluffing strategy.
* **Observability Advantage of Discrete Systems:** Just as selecting solely for a single visible trait in biological mutagenesis hides fatal systemic weaknesses, optimizing strictly for single-hand chip extraction hides long-horizon bankroll risk. Deterministic, bit-packed networks make these emergent policies directly inspectable down to individual bits.
* **Vulnerability Against Statistical / Floating-Point Bots:** While aggressive bluffs frequently force LLM-based bots to fold in short matches, specialized non-LLM statistical bots detect and exploit the overbetting pattern over longer samples when holding premium hands.

### Roadmap & Next Iterations
* **Higher-Resolution State Representation:** Widen input/output bit-vectors to encode finer-grained stack depths, pot odds, and bet-sizing histories.
* **Tournament-Horizon Fitness Function:** Replace per-hand chip resets with multi-hand survival matches that reward bankroll preservation and strategic folding.
* **Hardware Synthesis (Verilog / FPGA):** Port the branchless bit-packed BNN to Verilog to execute evolutionary search and inference directly in silicon, bypassing the von Neumann memory bottleneck.

---

## Minimalist Dependency Stack

BitwiseUltronic intentionally avoids heavy ML frameworks to maintain full control over memory layout, binary size, and CPU cache behavior:

```toml
[dependencies]
rayon = "=1.12.0"       # Work-stealing multithreading across CPU cores
rand = "0.10.4"         # Cross-ISA PRNG (x86_64, ARM64, RISC-V)
input_method = "0.1.0"  # Lightweight custom input crate authored in Rust
```

---

## Repository Structure

```text
├── KuhnPoker/           # Original floating-point MLP baseline
├── TexasHoldemUp/       # Core Rust BNN engine, branchless hand evaluator, & evolutionary trainer
├── C_Training_Node/     # Early C/low-level training node experiments
├── ReadModelToConst/    # Serialization tool exporting trained binary weights to static constants
├── champions/           # Checkpointed champion weight snapshots
├── ChipzenCompetition/  # Multi-stage Docker setup & Chipzen.ai tournament integration
├── index.html           # Static GitHub Pages interactive web demo
└── model.js             # Transpiled 77 KiB BNN forward pass for zero-backend browser inference
```

---

## Author

**Hadrian Lazic** Computer Science Undergraduate, San Diego State University (SDSU AI Club)  
*Systems Programming · Mechanical Sympathy · Compilers · Bitwise & Evolutionary AI*

* **GitHub:** [github.com/had2020](https://github.com/had2020)
* **Project Repository:** [Texas-Holdem-Up-Poker-Bitwise-AI](https://github.com/had2020/Texas-Holdem-Up-Poker-Bitwise-AI)
* **Chipzen Bot Profile:** [BitwiseUltronic on Chipzen.ai](https://chipzen.ai/bots/2266d74e-6acf-48a5-b6f3-88fd499dbabb/profile)
