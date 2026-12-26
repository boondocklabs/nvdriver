// SPDX-License-Identifier: MIT
//! Isolated VFIO guest test. Compile with rustc --edition 2024 -O cuda_gtt_pressure.rs.
//! Run with gtt=1 gtt_evict=1 gtt_evict_mapped=1 NVreg_GTTsize=768.
//! Require a dedicated device. Inspect the guest log for GTT migration in both
//! directions: readback alone cannot distinguish eviction from direct spill.
use std::{ffi::c_void, process::Command, thread::sleep, time::Duration};

const MIB: usize = 1 << 20;
const BLOCK: usize = 64 * MIB;

// External NVIDIA userspace API only. No driver-internal interfaces are used.
#[link(name = "cuda")]
unsafe extern "C" {
    fn cuInit(flags: u32) -> i32;
    fn cuDeviceGet(device: *mut i32, ordinal: i32) -> i32;
    fn cuDevicePrimaryCtxRetain(ctx: *mut *mut c_void, device: i32) -> i32;
    fn cuCtxSetCurrent(ctx: *mut c_void) -> i32;
    fn cuDevicePrimaryCtxRelease_v2(device: i32) -> i32;
    fn cuMemGetInfo_v2(free: *mut usize, total: *mut usize) -> i32;
    fn cuMemAlloc_v2(ptr: *mut u64, size: usize) -> i32;
    fn cuMemFree_v2(ptr: u64) -> i32;
    fn cuMemsetD32_v2(ptr: u64, value: u32, words: usize) -> i32;
    fn cuMemcpyDtoH_v2(dst: *mut u32, src: u64, size: usize) -> i32;
    fn cuCtxSynchronize() -> i32;
}

#[track_caller]
fn check(status: i32) {
    assert_eq!(status, 0, "CUDA status {status}");
}

fn main() {
    let child = std::env::args().nth(1).as_deref() == Some("pressure");
    let mut device = 0;
    let mut ctx = std::ptr::null_mut();
    let (mut free, mut total) = (0, 0);
    // SAFETY: live output slots, and the primary context remains retained
    // until every allocation has been read back and freed.
    unsafe {
        check(cuInit(0));
        check(cuDeviceGet(&mut device, 0));
        check(cuDevicePrimaryCtxRetain(&mut ctx, device));
        check(cuCtxSetCurrent(ctx));
        check(cuMemGetInfo_v2(&mut free, &mut total));
    }
    assert!(
        (8 * BLOCK..=128 * BLOCK).contains(&free),
        "unexpected free VRAM {free}"
    );
    let count = if child {
        free / BLOCK + 3
    } else {
        free / BLOCK / 2
    };
    println!(
        "GTT pressure={child} free_MiB={} request_MiB={}",
        free / MIB,
        count * BLOCK / MIB
    );
    let mut blocks = Vec::new();
    for index in 0..count {
        let mut ptr = 0;
        let value = 0x5130_0000 | ((child as u32) << 16) | index as u32;
        // SAFETY: each successful allocation has BLOCK bytes.
        unsafe {
            check(cuMemAlloc_v2(&mut ptr, BLOCK));
            check(cuMemsetD32_v2(ptr, value, BLOCK / 4));
        }
        blocks.push((ptr, value));
    }
    unsafe { check(cuCtxSynchronize()) };
    if !child {
        // Five seconds of inactivity plus two sampler ticks.
        sleep(Duration::from_secs(8));
        let status = Command::new(std::env::current_exe().unwrap())
            .arg("pressure")
            .status()
            .unwrap();
        assert!(status.success(), "pressure process failed: {status}");
    }
    let mut buffer = vec![0u32; MIB / 4];
    for pass in 0..if child { 1 } else { 4 } {
        if pass > 0 {
            sleep(Duration::from_secs(2));
        }
        for &(ptr, value) in &blocks {
            for offset in (0..BLOCK).step_by(MIB) {
                // SAFETY: each transfer fits both the allocation and buffer.
                unsafe {
                    check(cuMemcpyDtoH_v2(
                        buffer.as_mut_ptr(),
                        ptr + offset as u64,
                        MIB,
                    ))
                };
                assert!(
                    buffer.iter().all(|&word| word == value),
                    "bad block {value:#x} offset {offset}"
                );
            }
        }
        println!("GTT verified pressure={child} pass={pass} blocks={count}");
    }
    for (ptr, _) in blocks {
        unsafe { check(cuMemFree_v2(ptr)) };
    }
    unsafe {
        check(cuCtxSetCurrent(std::ptr::null_mut()));
        check(cuDevicePrimaryCtxRelease_v2(device));
    }
    println!("GTT complete pressure={child}");
}
