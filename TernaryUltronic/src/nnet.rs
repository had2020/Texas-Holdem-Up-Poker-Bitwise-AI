use krak_net_ml::cross_talk::{ca_rule110, gated_xor, residua_xor, ring_crosstalk};
use krak_net_ml::fs_net_helpers::*;
use krak_net_ml::ternary_ml::TrinarizedSpikingLayer;
use krak_net_ml::ternary_tessellation::*;

/*
Inputs thermometericals:
0: player chip amt (u64 thermometer)
1: enemy chip amt (u64 thermometer)
2: player bet amt (lo 32) | enemy bet amt (hi 32)
3: full pot amt (u64 thermometer)
4: effective stack (u64 thermometer)
5: player flops & round_stage (u64)
6: holes & full_hand_ranking (u64)
7: turn & attention_mask (u64)
*/

#[inline(always)]
fn unpack_bits<const CHUNKS: usize, const NEURONS: usize>(packed: &[u64; CHUNKS]) -> [u8; NEURONS] {
    let mut out = [0_u8; NEURONS];
    for c in 0..CHUNKS {
        let word = packed[c];
        let base = c * 64;
        for b in 0..64 {
            out[base + b] = ((word >> b) & 1) as u8;
        }
    }
    out
}

#[repr(C, align(64))]
#[derive(Copy, Clone)]
pub struct TernaryUltronic {
    pub l0: TrinarizedSpikingLayer<8, 512, 8>,
    pub l1: TrinarizedSpikingLayer<8, 512, 8>,
    pub l2: TrinarizedSpikingLayer<8, 512, 8>,
    pub l3: TrinarizedSpikingLayer<8, 256, 4>,
    pub l4: TrinarizedSpikingLayer<4, 128, 2>,
    pub l5: TrinarizedSpikingLayer<2, 64, 1>,
}

impl TernaryUltronic {
    pub fn new(mut seed: u64) -> Self {
        Self {
            l0: TrinarizedSpikingLayer::new(&mut seed),
            l1: TrinarizedSpikingLayer::new(&mut seed),
            l2: TrinarizedSpikingLayer::new(&mut seed),
            l3: TrinarizedSpikingLayer::new(&mut seed),
            l4: TrinarizedSpikingLayer::new(&mut seed),
            l5: TrinarizedSpikingLayer::new(&mut seed),
        }
    }

    pub fn save<P: AsRef<std::path::Path>>(&self, path: P) -> std::io::Result<()> {
        save_to_file(path, self)
    }

    pub fn load<P: AsRef<std::path::Path>>(path: P) -> std::io::Result<Box<Self>> {
        load_from_file(path)
    }

    pub fn send_tcp(&self, addr: &str) -> std::io::Result<()> {
        send_over_tcp(addr, self)
    }

    pub fn recv_tcp(bind_addr: &str) -> std::io::Result<Box<Self>> {
        recv_over_tcp(bind_addr)
    }

    #[inline(always)]
    pub fn full_forward(&mut self, inputs: [u64; 8]) -> u64 {
        let mut h_buf_512_0 = [0_u64; 8];
        let mut h_buf_512_1 = [0_u64; 8];
        let mut h_buf_256_0 = [0_u64; 4];
        let mut h_buf_128_0 = [0_u64; 2];
        let mut out = [0_u64; 1];

        self.l0.forward(&inputs, &mut h_buf_512_0);

        self.l1.forward(&h_buf_512_0, &mut h_buf_512_1);
        ca_rule110(&mut h_buf_512_1, &h_buf_512_0);

        self.l2.forward(&h_buf_512_1, &mut h_buf_512_0);
        gated_xor(&mut h_buf_512_0, &h_buf_512_1);

        self.l3.forward(&h_buf_512_0, &mut h_buf_256_0);
        residua_xor(&mut h_buf_256_0, &h_buf_512_0);

        self.l4.forward(&h_buf_256_0, &mut h_buf_128_0);
        ring_crosstalk(&mut h_buf_128_0, &h_buf_256_0);

        self.l5.forward(&h_buf_128_0, &mut out);
        out[0]
    }

    /// Runs a single stagnation-aware annealed tessellation pass across all layers.
    /// Returns the total number of accepted mutations.
    pub fn tessellate_pass(
        &mut self,
        inputs: &[u64; 8],
        targets: &[u64; 1],
        sched: SweepSchedule,
        rng: &mut u64,
    ) -> usize {
        let mut h0 = [0_u64; 8];
        let mut h1 = [0_u64; 8];
        let mut h2 = [0_u64; 8];
        let mut h3 = [0_u64; 4];
        let mut h4 = [0_u64; 2];
        let mut out = [0_u64; 1];

        self.l0.forward(inputs, &mut h0);
        self.l1.forward(&h0, &mut h1);
        ca_rule110(&mut h1, &h0);
        self.l2.forward(&h1, &mut h2);
        gated_xor(&mut h2, &h1);
        self.l3.forward(&h2, &mut h3);
        residua_xor(&mut h3, &h2);
        self.l4.forward(&h3, &mut h4);
        ring_crosstalk(&mut h4, &h3);
        self.l5.forward(&h4, &mut out);

        let mut acc_512 = [0_i32; 512];
        let mut acc_256 = [0_i32; 256];
        let mut acc_128 = [0_i32; 128];
        let mut acc_64 = [0_i32; 64];

        let t0: [u8; 512] = unpack_bits(&h0);
        let t1: [u8; 512] = unpack_bits(&h1);
        let t2: [u8; 512] = unpack_bits(&h2);
        let t3: [u8; 256] = unpack_bits(&h3);
        let t4: [u8; 128] = unpack_bits(&h4);
        let t5: [u8; 64] = unpack_bits(targets);

        let mut accepted = 0;
        accepted += self
            .l0
            .annealed_tessellation_pass(inputs, &t0, &mut acc_512, sched, rng);
        accepted += self
            .l1
            .annealed_tessellation_pass(&h0, &t1, &mut acc_512, sched, rng);
        accepted += self
            .l2
            .annealed_tessellation_pass(&h1, &t2, &mut acc_512, sched, rng);
        accepted += self
            .l3
            .annealed_tessellation_pass(&h2, &t3, &mut acc_256, sched, rng);
        accepted += self
            .l4
            .annealed_tessellation_pass(&h3, &t4, &mut acc_128, sched, rng);
        accepted += self
            .l5
            .annealed_tessellation_pass(&h4, &t5, &mut acc_64, sched, rng);
        accepted
    }
}
