use std::fs::File;
use std::io::{BufReader, Read, Result};
use std::mem::{MaybeUninit, size_of};
use std::path::Path;
use std::slice;

use input_method::input;

#[derive(Copy, Clone)]
#[repr(C, align(64))]
pub struct ForwardLayer<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize> {
    pub weights: [[u64; IN_CHUNKS]; OUT_NEURONS],
    pub thresholds: [u32; OUT_NEURONS],
}

#[derive(Copy, Clone)]
pub struct BinarizedLayer<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize>
{
    pub fwd: ForwardLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>,
}

#[inline]
unsafe fn as_bytes_mut<T>(val: &mut MaybeUninit<T>) -> &mut [u8] {
    unsafe { slice::from_raw_parts_mut(val.as_mut_ptr() as *mut u8, size_of::<T>()) }
}

pub fn load_from_file<P: AsRef<Path>, T>(path: P) -> Result<Box<T>> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut uninit = Box::<T>::new_uninit();
    reader.read_exact(unsafe { as_bytes_mut(&mut uninit) })?;
    Ok(unsafe { uninit.assume_init() })
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct NueralNet {
    // in: [5 chunks 320 bits] -> out: [8 chunks 512 neurons]
    pub l0: BinarizedLayer<5, 512, 8>,
    // in: [8 chunks 512 bits] -> out: [8 chunks 512 neurons]
    pub l1: BinarizedLayer<8, 512, 8>,
    // in: [8 chunks 512 bits] -> out: [4 chunks 256 neurons]
    pub l2: BinarizedLayer<8, 256, 4>,
    // in: [4 chunks 256 bits] -> out: [1 chunk  64 neurons]
    pub l3: BinarizedLayer<4, 64, 1>,
}

impl NueralNet {
    pub fn load<P: AsRef<std::path::Path>>(path: P) -> std::io::Result<Box<Self>> {
        load_from_file(path)
    }
}

fn main() {
    println!("Input file path to load and print weights of the 77Kb model as a rust const.");
    let path: String = input();
    let nnet: NueralNet = *load_from_file(path).expect("Failed to load file!");
}
