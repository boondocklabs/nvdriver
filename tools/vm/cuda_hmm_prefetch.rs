// SPDX-License-Identifier: MIT
//! Public CUDA prefetch of ordinary anonymous memory in a one-GPU Linux 7.3
//! x86-64 VFIO guest. Requires root to read PFNs, and CUDA 610+ userspace.
//! Build with rustc --edition 2024 -O tools/vm/cuda_hmm_prefetch.rs -o hmm-prefetch
//! Run timeout -k 3 40 ./hmm-prefetch on 4096
//! Use uvm_kchan=1 uvm_r620_faults=3 and uvm_hmm_migration=1 (on) or 0 (off).
//! Both modes require pageable access. Only "on" expects device-private PFNs.

#[path = "../cuda_uvm_probe.rs"]
mod cuda_uvm_probe;

use cuda_uvm_probe::{check, Advice, Cuda, Device, Library, PAGE_BYTES};
use std::{
    error::Error,
    ffi::c_void,
    fs::{self, File},
    io,
    os::unix::fs::FileExt,
    ptr,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const CPU: Device = -1;
const PAGEABLE_MEMORY_ACCESS: i32 = 88;

unsafe extern "C" {
    fn getpagesize() -> i32;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

fn residency(pm: &File, addr: usize, pages: usize, stage: &str) -> Result<(usize, usize)> {
    let ranges = fs::read_to_string("/proc/iomem")?;
    let device_ranges: Vec<_> = ranges
        .lines()
        .filter_map(|line| {
            let (span, label) = line.trim().split_once(" : ")?;
            if label != "nvidia-rs-hmm" {
                return None;
            }
            let (lo, hi) = span.split_once('-')?;
            Some(u64::from_str_radix(lo, 16).ok()?..=u64::from_str_radix(hi, 16).ok()?)
        })
        .collect();
    let mut buf = vec![0; pages * 8];
    pm.read_exact_at(&mut buf, (addr / PAGE_BYTES * 8) as u64)?;
    let (mut ram, mut private, mut matched) = (0, 0, 0);
    for bytes in buf.as_chunks::<8>().0 {
        let pte = u64::from_ne_bytes(*bytes);
        ram += usize::from(pte >> 63 == 1);
        // Linux 7.3 exposes SWP_DEVICE_WRITE/READ (28/29) with PFN as offset.
        if pte >> 62 == 1 && matches!(pte & 31, 28 | 29) {
            private += 1;
            let physical = ((pte & ((1 << 55) - 1)) >> 5) * PAGE_BYTES as u64;
            matched += usize::from(device_ranges.iter().any(|range| range.contains(&physical)));
        }
    }
    println!(
        "HMM {stage} pages={pages} present={ram} device_private={private} driver_pfn={matched}"
    );
    if matched != private {
        return Err("device-private PFNs outside nvidia-rs-hmm or PFN access denied".into());
    }
    Ok((ram, matched))
}

/// # Safety
/// The current CUDA context must belong to dev. The caller exclusively owns
/// the read/write anonymous mapping at p for bytes, throughout both transfers.
unsafe fn probe(
    cuda: &Cuda,
    api: &Advice,
    dev: Device,
    p: *mut c_void,
    bytes: usize,
    enabled: bool,
) -> Result<()> {
    let mut attr = 0;
    // SAFETY: dev has a live context and attr is writable for one CUDA integer.
    let rc = unsafe { (cuda.device_attribute)(&mut attr, PAGEABLE_MEMORY_ACCESS, dev) };
    check("cuDeviceGetAttribute(88)", rc).map_err(|e| e.to_string())?;
    println!("HMM cuda_device={dev} pageable_attr={attr} migration={enabled}");
    const MADV_NOHUGEPAGE: i32 = 15;
    // SAFETY: main owns this complete page-aligned mapping for the whole probe.
    if unsafe { madvise(p, bytes, MADV_NOHUGEPAGE) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let count = bytes / size_of::<u32>();
    let pattern = |i: usize| (i as u32).wrapping_mul(0x45d9f3b) ^ 0x87562341;
    for i in 0..count {
        // SAFETY: each aligned word is within the writable region before submission.
        unsafe { p.cast::<u32>().add(i).write_volatile(pattern(i)) };
    }
    let pages = bytes / PAGE_BYTES;
    let pm = File::open("/proc/self/pagemap")?;
    let location = |stage| residency(&pm, p.addr(), pages, stage);
    let system = (pages, 0);
    if location("initial")? != system {
        return Err("initial pages missing".into());
    }
    let prefetch = |dest, stage| -> Result<_> {
        // SAFETY: the mapping outlives the work on this context's default stream.
        let rc = unsafe { (api.prefetch)(p as u64, bytes, dest, ptr::null_mut()) };
        println!("HMM cuMemPrefetchAsync dest={dest} rc={rc}");
        check("cuMemPrefetchAsync", rc).map_err(|e| e.to_string())?;
        // SAFETY: synchronize the same default stream before inspecting placement.
        let rc = unsafe { (api.stream_sync)(ptr::null_mut()) };
        check("cuStreamSynchronize", rc).map_err(|e| e.to_string())?;
        location(stage)
    };
    let gpu = prefetch(dev, "after_gpu")?;
    let cpu = prefetch(CPU, "after_cpu")?;
    let mismatches = (0..count)
        .filter(|&i| {
            // SAFETY: all prefetch work completed, and i remains within the mapping.
            let actual = unsafe { p.cast::<u32>().add(i).read_volatile() };
            actual != pattern(i)
        })
        .count();
    println!("HMM words={count} mismatches={mismatches}");
    let expected = if enabled { (0, pages) } else { system };
    if attr != 1 || gpu != expected || cpu != system || mismatches != 0 {
        return Err("pageable capability, placement or contents failed".into());
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let enabled = match args.next().as_deref() {
        None | Some("on") => true,
        Some("off") => false,
        _ => return Err("usage: hmm-prefetch [on|off] [1..4096]".into()),
    };
    let pages = args
        .next()
        .map(|n| n.parse::<usize>())
        .transpose()?
        .unwrap_or(16);
    if !(1..=4096).contains(&pages) || args.next().is_some() {
        return Err("expected 1 to 4096 pages".into());
    }
    // SAFETY: getpagesize has no pointer arguments or preconditions.
    if unsafe { getpagesize() } != PAGE_BYTES as i32 {
        return Err("requires 4 KiB pages".into());
    }
    let lib = Library::open()?;
    let cuda = Cuda::load(&lib)?;
    let api = Advice::load(&lib)?;
    let dev = cuda.select_device(c"").map_err(|e| e.to_string())?;
    let mut ctx = ptr::null_mut();
    // SAFETY: CUDA initialized dev and ctx is a writable output pointer.
    let rc = unsafe { (cuda.context_create)(&mut ctx, 0, dev) };
    check("cuCtxCreate", rc).map_err(|e| e.to_string())?;
    let bytes = pages * PAGE_BYTES;
    const READ_WRITE: i32 = 3;
    const PRIVATE_ANONYMOUS: i32 = 0x22;
    // SAFETY: no fixed address, no file backing, and a checked nonzero length.
    let p = unsafe { mmap(ptr::null_mut(), bytes, READ_WRITE, PRIVATE_ANONYMOUS, -1, 0) };
    let failed = p.addr() == usize::MAX;
    let outcome = if failed {
        Err(io::Error::last_os_error().into())
    } else if p.is_null() {
        Err("unexpected mapping at address zero".into())
    } else {
        // SAFETY: context creation succeeded and this new mapping is ours
        // until the context is destroyed and munmap is called below.
        unsafe { probe(&cuda, &api, dev, p, bytes, enabled) }
    };
    // SAFETY: consume the current context once, including on a failed prefetch.
    let rc = unsafe { (cuda.context_destroy)(ctx) };
    // SAFETY: only the exact mapping created above can reach munmap.
    if !failed && unsafe { munmap(p, bytes) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    check("cuCtxDestroy", rc).map_err(|e| e.to_string())?;
    outcome?;
    println!("HMM PASS migration={enabled} pages={pages}");
    Ok(())
}
