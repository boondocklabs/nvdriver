// SPDX-License-Identifier: MIT
//! Fill VRAM, time device-local copies, then verify the entire working set.
//! Usage: vram_overcommit cuda|vk|gl [-c CHUNK_MIB] [-l LIMIT_MIB] [-s SEED] [-u UUID_HEX] [-w]
//! The default limit is 150% of reported VRAM. Spill can exhaust system RAM.
//! Each process holds its device allocations until the last acknowledgement.

use std::{
    ffi::c_void,
    io::{self, BufRead, Write},
    process::ExitCode,
    ptr::NonNull,
    time::Instant,
};

mod probe_library;
#[allow(dead_code)]
#[path = "vm/vulkan_abi.rs"]
mod vulkan_abi;

// Keep the dynamic symbols at the API boundary. A CUDA-only run needs no EGL
// or Vulkan installation. The loaded libraries remain resident until exit.
macro_rules! api {
    ($name:ident { $($field:ident: fn($($arg:ty),*) $(-> $out:ty)? = $symbol:literal;)* }) => {
        struct $name {
            $($field: unsafe extern "C" fn($($arg),*) $(-> $out)?,)*
        }
        impl $name {
            fn load(lib: &crate::probe_library::Library) -> Result<Self, String> {
                Ok(Self {
                    $($field: {
                        let symbol = lib.symbol($symbol)?;
                        // SAFETY: each declaration matches the named external API.
                        unsafe { std::mem::transmute(symbol.as_ptr()) }
                    },)*
                })
            }
        }
    };
}

#[path = "vram_overcommit/cuda.rs"]
mod cuda;
#[path = "vram_overcommit/gl.rs"]
mod gl;
#[path = "vram_overcommit/vulkan.rs"]
mod vulkan;

const MIB: usize = 1 << 20;
const MIN_CHUNK: usize = 2 * MIB;
const MAX_CHUNKS: usize = 4000;
// Each chunk starts at a different offset modulo 4096, even after splitting.
const SHIFT: usize = 17;

struct Options {
    api: String,
    chunk: usize,
    limit: Option<usize>,
    seed: u64,
    uuid: Option<String>,
    wait: bool,
}

fn mib(arg: &str) -> Result<usize, String> {
    arg.parse::<usize>()
        .ok()
        .filter(|n| (2..=1 << 30).contains(n) && arg.as_bytes()[0].is_ascii_digit())
        .and_then(|n| n.checked_mul(MIB))
        .ok_or_else(|| format!("bad size: {arg}"))
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let api = args.next().unwrap_or_default();
        if !matches!(api.as_str(), "cuda" | "vk" | "gl") {
            return Err("usage: vram_overcommit cuda|vk|gl [-c CHUNK_MIB] [-l LIMIT_MIB] [-s SEED] [-u UUID_HEX] [-w]".into());
        }
        let mut opts = Self {
            api,
            chunk: 64 * MIB,
            limit: None,
            seed: 1,
            uuid: None,
            wait: false,
        };
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("missing value for {arg}"))
            };
            match arg.as_str() {
                "-w" => opts.wait = true,
                "-u" => opts.uuid = Some(value()?),
                "-l" => opts.limit = Some(mib(&value()?)?),
                "-c" => opts.chunk = mib(&value()?)?,
                "-s" => {
                    let seed = value()?;
                    if !seed.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                        return Err(format!("bad seed: {seed}"));
                    }
                    opts.seed = match seed.strip_prefix("0x").or_else(|| seed.strip_prefix("0X")) {
                        Some(hex) if hex.starts_with('+') => {
                            return Err(format!("bad seed: {seed}"))
                        }
                        Some(hex) => u64::from_str_radix(hex, 16),
                        None if seed.starts_with('0') => u64::from_str_radix(&seed, 8),
                        None => seed.parse(),
                    }
                    .map_err(|_| format!("bad seed: {seed}"))?;
                }
                _ => return Err(format!("unknown argument: {arg}")),
            }
        }
        if !opts.chunk.is_power_of_two() {
            return Err("the chunk must be a power of two of at least 2 MiB".into());
        }
        Ok(opts)
    }

    // Must precede the first buffer allocation on every backend.
    fn identify(&self, uuid: [u8; 16]) -> Result<String, String> {
        if uuid == [0; 16] {
            return Err("GPU UUID unavailable".into());
        }
        let actual = format!("{:032x}", u128::from_be_bytes(uuid));
        if let Some(expected) = &self.uuid {
            if actual != *expected {
                return Err(format!("GPU mismatch: expected {expected}, got {actual}"));
            }
        }
        Ok(actual)
    }
}

struct Staging {
    base: NonNull<u8>,
    len: usize,
}

impl Staging {
    /// # Safety
    /// The backend owns a writable, host-coherent mapping of len bytes for the
    /// life of the probe. It waits for every device operation before CPU access.
    unsafe fn new(ptr: *mut c_void, len: usize) -> Result<Self, String> {
        let base = NonNull::new(ptr.cast::<u8>()).ok_or("staging buffer mapping failed")?;
        // SAFETY: the caller guarantees the mapping, which starts uninitialized.
        unsafe { base.as_ptr().write_bytes(0, len) };
        Ok(Self { base, len })
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: transfers are synchronous and this is the only CPU borrow.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.len) }
    }
}

enum Allocation<H> {
    Buffer(H),
    Refused(i32),
}

enum Transfer<H> {
    Upload(H),
    Download(H),
    Local(H, H),
}

impl<H> Transfer<H> {
    fn endpoints(self, staging: H) -> (H, H) {
        match self {
            Self::Upload(dest) => (staging, dest),
            Self::Download(src) => (src, staging),
            Self::Local(src, dest) => (src, dest),
        }
    }
}

trait Backend: Sized {
    type Handle: Copy;
    fn open(opts: &Options) -> Result<(Self, String, u64), String>;
    fn alloc(&mut self, bytes: usize) -> Result<Allocation<Self::Handle>, String>;
    fn staging(&mut self) -> &mut [u8];
    fn copy(&mut self, transfer: Transfer<Self::Handle>, bytes: usize) -> Result<(), String>;
    fn evictions(&self) -> Result<Option<(i32, i32)>, String> {
        Ok(None)
    }
}

fn reference(chunk: usize, seed: u64) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let len = chunk + SHIFT * MAX_CHUNKS + 8;
    data.try_reserve_exact(len)
        .map_err(|_| "no memory for the reference")?;
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    while data.len() < len - 7 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        data.extend_from_slice(&x.to_ne_bytes());
    }
    Ok(data)
}

fn timed<B: Backend>(gpu: &mut B, op: Transfer<B::Handle>, bytes: usize) -> Result<f64, String> {
    let start = Instant::now();
    gpu.copy(op, bytes)?;
    Ok(start.elapsed().as_secs_f64())
}

fn gbs(bytes: usize, seconds: f64) -> f64 {
    if seconds > 0.0 {
        bytes as f64 / seconds / 1e9
    } else {
        0.0
    }
}

fn acknowledge(input: &mut impl BufRead, wait: bool, phase: &str) -> Result<(), String> {
    if wait
        && input
            .read_line(&mut String::new())
            .map_err(|e| e.to_string())?
            == 0
    {
        return Err(format!("stdin closed {phase} the check"));
    }
    Ok(())
}

fn run<B: Backend>(
    opts: &Options,
    mut input: impl BufRead,
    mut out: impl Write,
) -> Result<u8, String> {
    let data = reference(opts.chunk, opts.seed)?;
    let (mut gpu, uuid, total) = B::open(opts)?;
    let limit = opts.limit.unwrap_or((total as usize / 2).saturating_mul(3));
    let scratch = match gpu.alloc(opts.chunk)? {
        Allocation::Buffer(buffer) => buffer,
        Allocation::Refused(code) => {
            return Err(format!("no video memory for the first chunk: {code}"))
        }
    };
    let (mut held, mut refused, mut size) = (0, 0, opts.chunk);
    let (mut up, mut peak) = (0.0, 0.0f64);
    let mut chunks = Vec::with_capacity(MAX_CHUNKS);
    while size >= MIN_CHUNK && chunks.len() < MAX_CHUNKS {
        if size > limit - held {
            size /= 2;
            continue;
        }
        let handle = match gpu.alloc(size)? {
            Allocation::Buffer(handle) => handle,
            Allocation::Refused(code) => {
                refused = code;
                size /= 2;
                continue;
            }
        };
        let start = chunks.len() * SHIFT;
        gpu.staging()[..size].copy_from_slice(&data[start..start + size]);
        let elapsed = timed(&mut gpu, Transfer::Upload(handle), size)?;
        up += elapsed;
        peak = peak.max(gbs(size, elapsed));
        chunks.push((handle, size));
        held += size;
    }
    // Measure only full chunks, after later allocations can evict earlier ones.
    let (mut low, mut high, mut slow) = (f64::INFINITY, 0.0f64, 0);
    for &(handle, size) in &chunks {
        if size == opts.chunk {
            let rate = gbs(
                size,
                timed(&mut gpu, Transfer::Local(handle, scratch), size)?,
            );
            if rate > 0.0 {
                low = low.min(rate);
                high = high.max(rate);
                slow += usize::from(peak > 0.0 && rate < 2.0 * peak);
            }
        }
    }
    if high == 0.0 {
        low = 0.0;
    }
    let extra = match gpu.evictions()? {
        None => String::new(),
        Some((count, mib)) => format!(r#", "evictions": {count}, "evicted_mib": {mib}"#),
    };
    writeln!(
        out,
        concat!(
            r#"{{"event": "filled", "api": "{}", "uuid_hex": "{}", "#,
            r#""reported_mib": {}, "scratch_mib": {}, "held_mib": {}, "chunks": {}, "#,
            r#""refused": {}, "upload_gbs": {:.1}, "local_min_gbs": {:.1}, "#,
            r#""local_max_gbs": {:.1}, "slow_chunks": {}{}}}"#
        ),
        opts.api,
        uuid,
        total / MIB as u64,
        opts.chunk / MIB,
        held / MIB,
        chunks.len(),
        refused,
        gbs(held, up),
        low,
        high,
        slow,
        extra
    )
    .and_then(|_| out.flush())
    .map_err(|e| e.to_string())?;
    acknowledge(&mut input, opts.wait, "before")?;

    let (mut down, mut bad) = (0.0, 0);
    for (i, &(handle, size)) in chunks.iter().enumerate() {
        gpu.staging()[..size].fill(0);
        down += timed(&mut gpu, Transfer::Download(handle), size)?;
        let start = i * SHIFT;
        if gpu.staging()[..size] != data[start..start + size] {
            eprintln!("chunk {i} has wrong contents");
            bad += 1;
        }
    }
    writeln!(
        out,
        r#"{{"event": "checked", "bad_chunks": {bad}, "download_gbs": {:.1}}}"#,
        gbs(held, down)
    )
    .and_then(|_| out.flush())
    .map_err(|e| e.to_string())?;
    acknowledge(&mut input, opts.wait, "after")?;
    Ok(u8::from(bad != 0))
}

fn main() -> ExitCode {
    let result = Options::parse(std::env::args().skip(1)).and_then(|opts| {
        let io = (io::stdin().lock(), io::stdout().lock());
        match opts.api.as_str() {
            "cuda" => run::<cuda::Cuda>(&opts, io.0, io.1),
            "vk" => run::<vulkan::Device>(&opts, io.0, io.1),
            _ => run::<gl::OpenGl>(&opts, io.0, io.1),
        }
    });
    match result {
        Ok(code) => code.into(),
        Err(error) => {
            eprintln!("{error}");
            2.into()
        }
    }
}

#[cfg(test)]
#[path = "../tests/offline/vram_overcommit_fixture.rs"]
mod tests;
