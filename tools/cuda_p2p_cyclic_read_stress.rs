// SPDX-License-Identifier: MIT
//! Concurrent CUDA PCIe P2P reads across a ring of 2–16 GPUs.
//! Build: rustc --edition=2024 -O tools/cuda_p2p_cyclic_read_stress.rs -o target/hardware-hello/cuda-p2p-cyclic-read-stress

mod cuda_stress_probe;
mod cuda_uvm_probe;

use cuda_stress_probe::*;
use std::{ffi::CStr, fmt::Display, process::ExitCode, ptr};

const MAX_GPUS: i32 = 16;
const WORDS: usize = 131072;
const BYTES: usize = WORDS * size_of::<u32>();
const ROUNDS: u32 = 8;
const PEER_ACCESS_UNSUPPORTED: Status = 217;

const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry p2p_cyclic_read(
    .param .u64 peer_src_ptr,
    .param .u64 local_dst_ptr,
    .param .u32 round_xor,
    .param .u32 count
) {
    .reg .u32 %r<9>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE;
    ld.param.u64 %rd1, [peer_src_ptr];
    ld.param.u64 %rd2, [local_dst_ptr];
    ld.param.u32 %r6, [round_xor];
    mul.wide.u32 %rd3, %r4, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r7, [%rd4];
    xor.b32 %r8, %r7, %r6;
    st.global.u32 [%rd5], %r8;
DONE:
    ret;
}
";

entry_points! {
    Peer {
        device_attribute: fn(*mut i32, i32, Device) = c"cuDeviceGetAttribute";
        can_access: fn(*mut i32, Device, Device) = c"cuDeviceCanAccessPeer";
        enable: fn(Context, u32) = c"cuCtxEnablePeerAccess";
        disable: fn(Context) = c"cuCtxDisablePeerAccess";
    }
}

#[derive(Default)]
struct Gpu {
    device: Device,
    kernel: Kernel,
    source: DevicePtr,
    dest: DevicePtr,
    peer_enabled: bool,
    mismatches: u32,
    timeouts: u32,
    digest: u64,
}

fn status(gpu: impl Display, name: &str, code: Status) -> Result<(), Status> {
    if code == 0 {
        Ok(())
    } else {
        eprintln!("GPU {gpu}: {name} failed with {code}");
        Err(code)
    }
}

fn pattern(gpu: usize, word: usize) -> u32 {
    (((gpu as u32) + 1) << 24) ^ (word as u32).wrapping_mul(2654435761) ^ 0x5a3c9617
}

fn exercise(
    runtime: &Runtime,
    peer: &Peer,
    gpus: &mut [Gpu],
    input: &mut [u32],
    output: &mut [u32],
    unsupported: &mut Option<(usize, usize)>,
) -> Result<(), Status> {
    let count = gpus.len();
    for (index, gpu) in gpus.iter_mut().enumerate() {
        unsafe {
            status(
                index,
                "cuDeviceGet",
                (runtime.device_get)(&mut gpu.device, index as i32),
            )?;
            status(
                index,
                "cuCtxCreate_v2",
                (runtime.context_create)(&mut gpu.kernel.context, 0, gpu.device),
            )?;
            let ptx = cuda_uvm_probe::device_ptx(PTX, gpu.device, peer.device_attribute);
            status(
                index,
                "cuModuleLoadData",
                (runtime.module_load)(&mut gpu.kernel.module, ptx.as_ptr().cast()),
            )?;
            status(
                index,
                "cuModuleGetFunction",
                (runtime.module_function)(
                    &mut gpu.kernel.function,
                    gpu.kernel.module,
                    c"p2p_cyclic_read".as_ptr(),
                ),
            )?;
            status(
                index,
                "cuMemAlloc_v2",
                (runtime.alloc)(&mut gpu.source, BYTES),
            )?;
            status(
                index,
                "cuMemAlloc_v2",
                (runtime.alloc)(&mut gpu.dest, BYTES),
            )?;
            for (word, value) in input.iter_mut().enumerate() {
                *value = pattern(index, word);
            }
            status(
                index,
                "cuMemcpyHtoD_v2",
                (runtime.upload)(gpu.source, input.as_ptr().cast(), BYTES),
            )?;
        }
    }

    for index in 0..count {
        let next = (index + 1) % count;
        let mut can = 0;
        unsafe {
            status(
                index,
                "cuDeviceCanAccessPeer",
                (peer.can_access)(&mut can, gpus[index].device, gpus[next].device),
            )?;
            if can == 0 {
                *unsupported = Some((index, next));
                eprintln!("Peer access is unsupported from GPU {index} to GPU {next}");
                return Err(PEER_ACCESS_UNSUPPORTED);
            }
            status(
                index,
                "cuCtxSetCurrent",
                (runtime.context_current)(gpus[index].kernel.context),
            )?;
            status(
                index,
                "cuCtxEnablePeerAccess",
                (peer.enable)(gpus[next].kernel.context, 0),
            )?;
        }
        gpus[index].peer_enabled = true;
    }

    for round in 0..ROUNDS {
        let mask = 0x13579bdfu32.wrapping_mul(round + 1);
        // Submit the entire ring before waiting on any context.
        for index in 0..count {
            let gpu = &gpus[index];
            let mut source = gpus[(index + 1) % count].source;
            let mut dest = gpu.dest;
            let mut mask_arg = mask;
            let mut words = WORDS as u32;
            unsafe {
                status(
                    index,
                    "cuCtxSetCurrent",
                    (runtime.context_current)(gpu.kernel.context),
                )?
            };
            status(
                index,
                "cuLaunchKernel",
                runtime.launch_1d(
                    gpu.kernel.function,
                    words,
                    ptr::null_mut(),
                    &mut [
                        argument(&mut source),
                        argument(&mut dest),
                        argument(&mut mask_arg),
                        argument(&mut words),
                    ],
                ),
            )?;
        }
        for (index, gpu) in gpus.iter().enumerate() {
            unsafe {
                status(
                    index,
                    "cuCtxSetCurrent",
                    (runtime.context_current)(gpu.kernel.context),
                )?;
                status(index, "cuCtxSynchronize", (runtime.context_sync)())?;
            }
        }
        for (index, gpu) in gpus.iter_mut().enumerate() {
            let next = (index + 1) % count;
            unsafe {
                status(
                    index,
                    "cuCtxSetCurrent",
                    (runtime.context_current)(gpu.kernel.context),
                )?;
                status(
                    index,
                    "cuMemcpyDtoH_v2",
                    (runtime.download)(output.as_mut_ptr().cast(), gpu.dest, BYTES),
                )?;
            }
            for (word, &actual) in output.iter().enumerate() {
                if actual != pattern(next, word) ^ mask {
                    gpu.mismatches += 1;
                    gpu.timeouts += u32::from(actual ^ mask == u32::MAX);
                }
            }
            if round == ROUNDS - 1 {
                gpu.digest = hash_bytes(
                    HASH_OFFSET,
                    output.iter().flat_map(|word| word.to_ne_bytes()),
                );
            }
        }
    }
    Ok(())
}

fn cleanup(runtime: &Runtime, peer: &Peer, gpus: &[Gpu]) -> Status {
    let mut first = 0;
    let mut record = |index: usize, call: &str, rc: Status| {
        if let Err(error) = status(index, call, rc) {
            if first == 0 {
                first = error;
            }
        }
        rc == 0
    };
    for (index, gpu) in gpus.iter().enumerate().filter(|(_, gpu)| gpu.peer_enabled) {
        unsafe {
            if record(
                index,
                "cuCtxSetCurrent",
                (runtime.context_current)(gpu.kernel.context),
            ) {
                let next = gpus[(index + 1) % gpus.len()].kernel.context;
                record(index, "cuCtxDisablePeerAccess", (peer.disable)(next));
            }
        }
    }
    for (index, gpu) in gpus
        .iter()
        .enumerate()
        .filter(|(_, gpu)| !gpu.kernel.context.is_null())
    {
        unsafe {
            // A failed context switch must not free memory belonging to another GPU.
            if record(
                index,
                "cuCtxSetCurrent",
                (runtime.context_current)(gpu.kernel.context),
            ) {
                for allocation in [gpu.source, gpu.dest] {
                    if allocation != 0 {
                        record(index, "cuMemFree_v2", (runtime.free)(allocation));
                    }
                }
                if !gpu.kernel.module.is_null() {
                    record(
                        index,
                        "cuModuleUnload",
                        (runtime.module_unload)(gpu.kernel.module),
                    );
                }
            }
            record(
                index,
                "cuCtxDestroy_v2",
                (runtime.context_destroy)(gpu.kernel.context),
            );
        }
    }
    first
}

fn print_list(values: impl IntoIterator<Item = impl Display>) {
    for (index, value) in values.into_iter().enumerate() {
        if index != 0 {
            print!(",");
        }
        print!("{value}");
    }
}

fn host_words() -> Result<Vec<u32>, std::collections::TryReserveError> {
    let mut words = Vec::new();
    words.try_reserve_exact(WORDS)?;
    words.resize(WORDS, 0);
    Ok(words)
}

fn run(runtime: &Runtime, peer: &Peer) -> ExitCode {
    let mut count = 0;
    let code = unsafe {
        status(-1, "cuInit", (runtime.init)(0))
            .and_then(|()| status(-1, "cuDeviceGetCount", (runtime.device_count)(&mut count)))
    };
    if code.is_err() || !(2..=MAX_GPUS).contains(&count) {
        let code = code.err().unwrap_or(0);
        println!(r#"{{"passed":false,"rc":{code},"device_count":{count}}}"#);
        return 1.into();
    }

    let (Ok(mut input), Ok(mut output)) = (host_words(), host_words()) else {
        eprintln!("malloc({BYTES}) failed");
        return 2.into();
    };
    let mut gpus: Vec<_> = (0..count).map(|_| Gpu::default()).collect();
    let mut unsupported = None;
    let code = exercise(
        runtime,
        peer,
        &mut gpus,
        &mut input,
        &mut output,
        &mut unsupported,
    )
    .err()
    .unwrap_or(0);
    let rc_teardown = cleanup(runtime, peer, &gpus);

    let mismatches: u32 = gpus.iter().map(|gpu| gpu.mismatches).sum();
    let timeouts: u32 = gpus.iter().map(|gpu| gpu.timeouts).sum();
    let passed = code == 0 && rc_teardown == 0 && mismatches == 0 && timeouts == 0;
    print!(
        concat!(
            r#"{{"passed":{},"rc":{},"rc_teardown":{},"device_count":{},"bytes_per_gpu":{},"rounds":{},"#,
            r#""total_mismatches":{},"total_ff_timeouts":{},"per_gpu_mismatches":["#
        ),
        passed, code, rc_teardown, count, BYTES, ROUNDS, mismatches, timeouts
    );
    print_list(gpus.iter().map(|gpu| gpu.mismatches));
    print!(r#"],"per_gpu_ff_timeouts":["#);
    print_list(gpus.iter().map(|gpu| gpu.timeouts));
    print!(r#"],"per_gpu_digests":["#);
    print_list(gpus.iter().map(|gpu| format!(r#""0x{:016x}""#, gpu.digest)));
    print!("]");
    if let Some((source, peer)) = unsupported {
        print!(r#","unsupported_peer_access":{{"source_gpu":{source},"peer_gpu":{peer}}}"#);
    }
    println!("}}");
    u8::from(!passed).into()
}

fn main() -> ExitCode {
    let library = match open_library(false) {
        Ok(library) => library,
        Err(error) => return report_loader_error(error),
    };
    let loaded = Runtime::load(&library).and_then(|runtime| Ok((runtime, Peer::load(&library)?)));
    let result = match loaded {
        Ok((runtime, peer)) => run(&runtime, &peer),
        Err(error) => report_loader_error(error),
    };
    // All calls through function pointers from this library have completed.
    unsafe { library.close() };
    result
}
