use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Result, Write};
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

impl<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize>
    ForwardLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>
{
    fn write_rust_literal<W: Write>(&self, out: &mut W) -> Result<()> {
        writeln!(out, "ForwardLayer {{")?;
        writeln!(out, "            weights: [")?;
        for row in &self.weights {
            write!(out, "                [")?;
            for (i, &w) in row.iter().enumerate() {
                if i > 0 {
                    write!(out, ", ")?;
                }
                write!(out, "0x{:016X}", w)?;
            }
            writeln!(out, "],")?;
        }
        writeln!(out, "            ],")?;
        write!(out, "            thresholds: [")?;
        for (i, &t) in self.thresholds.iter().enumerate() {
            if i % 16 == 0 {
                write!(out, "\n                ")?;
            }
            write!(out, "{}, ", t)?;
        }
        writeln!(out, "\n            ],")?;
        write!(out, "        }}")
    }

    fn write_js_literal<W: Write>(&self, out: &mut W) -> Result<()> {
        writeln!(out, "{{")?;
        writeln!(out, "        inChunks: {IN_CHUNKS},")?;
        writeln!(out, "        outNeurons: {OUT_NEURONS},")?;
        writeln!(out, "        outChunks: {OUT_CHUNKS},")?;
        writeln!(out, "        weights: new BigUint64Array([")?;
        for row in &self.weights {
            write!(out, "            ")?;
            for (i, &w) in row.iter().enumerate() {
                if i > 0 {
                    write!(out, ", ")?;
                }
                write!(out, "0x{:016X}n", w)?;
            }
            writeln!(out, ",")?;
        }
        writeln!(out, "        ]),")?;
        write!(out, "        thresholds: new Uint32Array([")?;
        for (i, &t) in self.thresholds.iter().enumerate() {
            if i % 16 == 0 {
                write!(out, "\n            ")?;
            }
            write!(out, "{}, ", t)?;
        }
        writeln!(out, "\n        ]),")?;
        write!(out, "    }}")
    }
}

#[derive(Copy, Clone)]
#[repr(transparent)]
pub struct BinarizedLayer<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize>
{
    pub fwd: ForwardLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>,
}

impl<const IN_CHUNKS: usize, const OUT_NEURONS: usize, const OUT_CHUNKS: usize>
    BinarizedLayer<IN_CHUNKS, OUT_NEURONS, OUT_CHUNKS>
{
    fn write_rust_literal<W: Write>(&self, out: &mut W) -> Result<()> {
        writeln!(out, "BinarizedLayer {{")?;
        write!(out, "        fwd: ")?;
        self.fwd.write_rust_literal(out)?;
        writeln!(out, ",")?;
        write!(out, "    }}")
    }

    fn write_js_literal<W: Write>(&self, out: &mut W) -> Result<()> {
        self.fwd.write_js_literal(out)
    }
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
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Box<Self>> {
        load_from_file(path)
    }

    pub fn export_as_rust_const<P: AsRef<Path>>(
        &self,
        out_path: P,
        const_name: &str,
    ) -> Result<()> {
        let file = File::create(out_path)?;
        let mut out = BufWriter::with_capacity(256 * 1024, file);

        writeln!(
            out,
            "// Auto-generated model weights ({} bytes)",
            size_of::<Self>()
        )?;
        writeln!(out, "pub const {const_name}: NueralNet = NueralNet {{")?;

        write!(out, "    l0: ")?;
        self.l0.write_rust_literal(&mut out)?;
        writeln!(out, ",")?;

        write!(out, "    l1: ")?;
        self.l1.write_rust_literal(&mut out)?;
        writeln!(out, ",")?;

        write!(out, "    l2: ")?;
        self.l2.write_rust_literal(&mut out)?;
        writeln!(out, ",")?;

        write!(out, "    l3: ")?;
        self.l3.write_rust_literal(&mut out)?;
        writeln!(out, ",")?;

        writeln!(out, "}};")?;
        out.flush()
    }

    pub fn export_as_js_const<P: AsRef<Path>>(&self, out_path: P, const_name: &str) -> Result<()> {
        let file = File::create(out_path)?;
        let mut out = BufWriter::with_capacity(256 * 1024, file);

        writeln!(
            out,
            "// Auto-generated model weights ({} bytes)",
            size_of::<Self>()
        )?;
        writeln!(out, "const {const_name} = Object.freeze({{")?;

        write!(out, "    l0: ")?;
        self.l0.write_js_literal(&mut out)?;
        writeln!(out, ",")?;

        write!(out, "    l1: ")?;
        self.l1.write_js_literal(&mut out)?;
        writeln!(out, ",")?;

        write!(out, "    l2: ")?;
        self.l2.write_js_literal(&mut out)?;
        writeln!(out, ",")?;

        write!(out, "    l3: ")?;
        self.l3.write_js_literal(&mut out)?;
        writeln!(out, ",")?;

        writeln!(out, "}});")?;
        out.flush()
    }
}

fn main() {
    println!("Input file path to load the 77KB model:");
    let in_path: String = input();
    let nnet: Box<NueralNet> = NueralNet::load(in_path.trim()).expect("Failed to load file!");

    println!("Output format ([1] Rust .rs, [2] JavaScript .js):");
    let choice: String = input();

    match choice.trim() {
        "2" | "js" | "JS" => {
            println!("Output .js file path (ex: model_weights.js):");
            let out_path: String = input();
            nnet.export_as_js_const(out_path.trim(), "MODEL")
                .expect("Failed to write JS const file!");
            println!("Wrote JS MODEL const to {}", out_path.trim());
        }
        _ => {
            println!("Output .rs file path (ex: model_weights.rs):");
            let out_path: String = input();
            nnet.export_as_rust_const(out_path.trim(), "MODEL")
                .expect("Failed to write Rust const file!");
            println!("Wrote Rust MODEL const to {}", out_path.trim());
        }
    }
}
