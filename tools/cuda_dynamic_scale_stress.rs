// SPDX-License-Identifier: MIT
//! Dynamic CUDA storage across devices, managed ranges, and context waves.
//! Build: rustc --edition=2024 -O tools/cuda_dynamic_scale_stress.rs -o target/hardware-hello/cuda-dynamic-scale-stress

mod cuda_scale_probe;
mod cuda_stress_probe;
mod cuda_uvm_probe;

use cuda_scale_probe::{
    device_input, launch, mismatch, run_waves, transform, wave_steps, Teardown, WaveConfig,
    WaveSteps, NAME, PTX,
};
use cuda_stress_probe::*;
use std::{process::ExitCode, ptr};

const BUFFERS: usize = 640;
const WORDS: usize = 1024;
const RANGES: usize = 48;
const RANGE_WORDS: usize = 4096;
const CONTEXTS: usize = 24;
const WAVES: usize = 2;
const STREAMS: usize = 2;
const EVENTS: usize = 8;

fn small_buffers(
    runtime: &Runtime,
    kernels: &[Kernel],
    cleanup: &mut Teardown,
) -> Result<u64, Failure> {
    let mut buffers = [0; BUFFERS];
    let mut input = [0; WORDS];
    let mut output = [0; WORDS];
    let kernel = |index| &kernels[index % kernels.len()];

    for (index, address) in buffers.iter_mut().enumerate() {
        runtime.set_current(kernel(index).context, "phase1_set_ctx")?;
        *address = runtime.allocate(size_of_val(&input), "phase1_alloc_4k")?;
        for (word, value) in input.iter_mut().enumerate() {
            *value = device_input(index, word);
        }
        runtime.upload_words(*address, &input, "phase1_htod")?;
    }
    for (index, &address) in buffers.iter().enumerate() {
        let kernel = kernel(index);
        runtime.set_current(kernel.context, "phase1_launch_ctx")?;
        let (mask, add) = small_transform(index);
        check(
            "phase1_launch",
            launch(
                runtime,
                kernel.function,
                address,
                mask,
                add,
                WORDS as u32,
                ptr::null_mut(),
            ),
        )?;
    }
    sync_all(runtime, kernels, "phase1_sync_ctx", "phase1_sync")?;

    let mut digest = HASH_OFFSET;
    for (index, &address) in buffers.iter().enumerate() {
        runtime.set_current(kernel(index).context, "phase1_dtoh_ctx")?;
        runtime.download_words(&mut output, address, "phase1_dtoh")?;
        let (mask, add) = small_transform(index);
        if let Some((word, actual, expected)) = mismatch(&output, |word| {
            transform(device_input(index, word), mask, add)
        }) {
            return Err(Failure::Verify {
                step: "phase1_verify",
                message: format!("phase1 mismatch buf={index} word={word} got=0x{actual:08x} exp=0x{expected:08x}"),
            });
        }
        digest = hash_ends(digest, &output);
    }
    for (index, address) in buffers.into_iter().enumerate() {
        let status = unsafe { (runtime.context_current)(kernel(index).context) };
        cleanup.record("phase1_free_ctx", status);
        if status == 0 {
            cleanup.record("phase1_free", unsafe { (runtime.free)(address) });
        }
    }
    Ok(digest)
}

fn managed_ranges(
    runtime: &Runtime,
    managed: &Managed,
    cleanup: &mut Teardown,
    kernels: &[Kernel],
    mut digest: u64,
) -> Result<u64, Failure> {
    let mut ranges = [0; RANGES];
    let kernel = |index| &kernels[index % kernels.len()];

    for (index, address) in ranges.iter_mut().enumerate() {
        runtime.set_current(kernel(index).context, "phase2_alloc_ctx")?;
        check("phase2_alloc_managed", unsafe {
            (managed.alloc)(
                address,
                RANGE_WORDS * size_of::<u32>(),
                cuda_uvm_probe::ATTACH_GLOBAL,
            )
        })?;
        if *address == 0 {
            return Err(Failure::Verify {
                step: "phase2_alloc_managed_null",
                message: format!("phase2 null managed pointer for range={index}"),
            });
        }
        // CUDA allocated this range, and its kernel has not been launched yet.
        let input =
            unsafe { std::slice::from_raw_parts_mut(cuda_uvm_probe::word(*address), RANGE_WORDS) };
        for (word, value) in input.iter_mut().enumerate() {
            *value = managed_input(index, word);
        }
    }
    for (index, &address) in ranges.iter().enumerate() {
        let kernel = kernel(index);
        runtime.set_current(kernel.context, "phase2_launch_ctx")?;
        let (mask, add) = managed_transform(index);
        check(
            "phase2_launch",
            launch(
                runtime,
                kernel.function,
                address,
                mask,
                add,
                RANGE_WORDS as u32,
                ptr::null_mut(),
            ),
        )?;
    }
    sync_all(runtime, kernels, "phase2_sync_ctx", "phase2_sync")?;

    for (index, &address) in ranges.iter().enumerate() {
        // Both CUDA and CPU access the same range, with the CUDA contexts now idle.
        let output =
            unsafe { std::slice::from_raw_parts(cuda_uvm_probe::word(address), RANGE_WORDS) };
        let (mask, add) = managed_transform(index);
        if let Some((word, actual, expected)) = mismatch(output, |word| {
            transform(managed_input(index, word), mask, add)
        }) {
            return Err(Failure::Verify {
                step: "phase2_verify",
                message: format!("phase2 mismatch range={index} word={word} got=0x{actual:08x} exp=0x{expected:08x}"),
            });
        }
        digest = hash_ends(digest, output);
    }
    for (index, address) in ranges.into_iter().enumerate() {
        let status = unsafe { (runtime.context_current)(kernel(index).context) };
        cleanup.record("phase2_free_ctx", status);
        if status == 0 {
            cleanup.record("phase2_free", unsafe { (runtime.free)(address) });
        }
    }
    Ok(digest)
}

fn sync_all(
    runtime: &Runtime,
    kernels: &[Kernel],
    set: &'static str,
    sync: &'static str,
) -> Result<(), Failure> {
    for kernel in kernels {
        runtime.set_current(kernel.context, set)?;
        check(sync, unsafe { (runtime.context_sync)() })?;
    }
    Ok(())
}

fn small_transform(index: usize) -> (u32, u32) {
    (0x5A3C9617 ^ index as u32, (index * 17 + 3) as u32)
}

fn managed_input(index: usize, word: usize) -> u32 {
    0x13579BDF ^ ((index as u32) << 16) ^ word as u32
}

fn managed_transform(index: usize) -> (u32, u32) {
    (0xA5A55A5A ^ index as u32, (index * 31 + 7) as u32)
}

fn run((runtime, managed, events): (Runtime, Managed, Events)) -> Result<ExitCode, Failure> {
    let gpu_count = device_count(&runtime)?.min(8);
    let mut devices = Vec::with_capacity(gpu_count);
    let mut kernels = Vec::with_capacity(gpu_count);
    for ordinal in 0..gpu_count {
        let device = device(&runtime, ordinal)?;
        let kernel = Kernel::open(
            &runtime,
            device,
            PTX,
            NAME,
            [
                "cuCtxCreate_base",
                "cuModuleLoadData_base",
                "cuModuleGetFunction_base",
            ],
        )?;
        devices.push(device);
        kernels.push(kernel);
    }

    let mut cleanup = Teardown {
        stop_on_failure: true,
        ..Teardown::default()
    };
    let mut digest = small_buffers(&runtime, &kernels, &mut cleanup)?;
    let mut ranges = 0;
    if cleanup.first.is_none() {
        ranges = RANGES;
        digest = managed_ranges(&runtime, &managed, &mut cleanup, &kernels, digest)?;
    }
    for kernel in kernels {
        let status = unsafe { (runtime.context_current)(kernel.context) };
        cleanup.record("base_cleanup_ctx", status);
        cleanup.close(
            &runtime,
            kernel,
            status == 0,
            ["base_module_unload", "base_ctx_destroy"],
        );
    }

    let config = WaveConfig {
        waves: WAVES,
        last_event: 1,
        select_stream: |_| 0,
        steps: wave_steps!("phase3", "_ev1"),
    };
    let digest = run_waves::<CONTEXTS, STREAMS, EVENTS, WORDS>(
        config,
        &runtime,
        &events,
        &devices,
        digest,
        &mut cleanup,
    )?;
    let (status, failure) = match cleanup.first {
        Some((step, status)) => (
            status,
            format!(r#","failed_step":"{step}","cu_result":{status}"#),
        ),
        None => (0, String::new()),
    };
    let contexts = CONTEXTS * cleanup.waves_started;
    println!(
        concat!(
            r#"{{"passed":{},"gpu_count":{},"small_bufs_total":{},"managed_ranges_total":{},"#,
            r#""concurrent_contexts_per_wave":{},"total_contexts":{},"total_streams":{},"#,
            r#""total_events":{},"digest":"0x{:016x}","rc_teardown":{}{}}}"#,
        ),
        status == 0,
        gpu_count,
        BUFFERS,
        ranges,
        CONTEXTS,
        contexts,
        contexts * STREAMS,
        contexts * EVENTS,
        digest,
        status,
        failure,
    );
    Ok(if status == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    scale_main(
        |lib| Ok((Runtime::load(lib)?, Managed::load(lib)?, Events::load(lib)?)),
        run,
    )
}
