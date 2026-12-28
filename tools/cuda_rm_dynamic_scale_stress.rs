// SPDX-License-Identifier: MIT
//! RM storage stress with 3,200 distinct 2 MiB CUDA allocations and 12 context waves.
//! Build: rustc --edition=2024 -O tools/cuda_rm_dynamic_scale_stress.rs -o target/hardware-hello/cuda-rm-dynamic-scale-stress

mod cuda_scale_probe;
mod cuda_stress_probe;
mod cuda_uvm_probe;

use cuda_scale_probe::{
    device_input, launch, mismatch, run_waves, transform, wave_steps, Teardown, WaveConfig,
    WaveSteps, NAME, PTX,
};
use cuda_stress_probe::*;
use std::{process::ExitCode, ptr};

const BUFFERS: usize = 3200;
const BUFFER_BYTES: usize = 2 << 20;
const CHECK_WORDS: usize = 256;
const WAVES: usize = 12;
const CONTEXTS: usize = 6;
const STREAMS: usize = 48;
const EVENTS: usize = 192;
const WAVE_WORDS: usize = 1024;

fn large_buffers(
    runtime: &Runtime,
    device: Device,
    cleanup: &mut Teardown,
) -> Result<u64, Failure> {
    let kernel = Kernel::open(
        runtime,
        device,
        PTX,
        NAME,
        ["phase1_ctx_create", "phase1_mod_load", "phase1_get_fn"],
    )?;
    let mut buffers = Vec::new();
    let close_steps = ["phase1_mod_unload", "phase1_ctx_destroy"];
    if buffers.try_reserve_exact(BUFFERS).is_err() {
        cleanup.close(runtime, kernel, true, close_steps);
        return Err(Failure::Host {
            message: "unable to reserve 3200 buffer handles",
            exit: 2,
        });
    }
    let mut input = [0; CHECK_WORDS];
    let mut output = [0; CHECK_WORDS];

    for index in 0..BUFFERS {
        let address = runtime.allocate(BUFFER_BYTES, "phase1_alloc_2m")?;
        for (word, value) in input.iter_mut().enumerate() {
            *value = device_input(index, word);
        }
        runtime.upload_words(address, &input, "phase1_htod")?;
        buffers.push(address);
    }
    for (index, &address) in buffers.iter().enumerate() {
        let (mask, add) = buffer_transform(index);
        check(
            "phase1_launch",
            launch(
                runtime,
                kernel.function,
                address,
                mask,
                add,
                CHECK_WORDS as u32,
                ptr::null_mut(),
            ),
        )?;
    }
    check("phase1_sync", unsafe { (runtime.context_sync)() })?;

    let mut digest = HASH_OFFSET;
    for (index, &address) in buffers.iter().enumerate() {
        runtime.download_words(&mut output, address, "phase1_dtoh")?;
        let (mask, add) = buffer_transform(index);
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
    for address in buffers {
        cleanup.record("phase1_free", unsafe { (runtime.free)(address) });
    }
    cleanup.close(runtime, kernel, true, close_steps);
    Ok(digest)
}

fn buffer_transform(index: usize) -> (u32, u32) {
    (0x5A3C9617 ^ index as u32, (index * 17 + 3) as u32)
}

fn run((runtime, events): (Runtime, Events)) -> Result<ExitCode, Failure> {
    device_count(&runtime)?;
    let device = device(&runtime, 0)?;
    let mut cleanup = Teardown::default();
    let digest = large_buffers(&runtime, device, &mut cleanup)?;
    let config = WaveConfig {
        waves: WAVES,
        last_event: EVENTS - 1,
        select_stream: |number| number % STREAMS,
        steps: wave_steps!("phase2", "_ev_end"),
    };
    let digest = run_waves::<CONTEXTS, STREAMS, EVENTS, WAVE_WORDS>(
        config,
        &runtime,
        &events,
        &[device],
        digest,
        &mut cleanup,
    )?;
    let (status, failure) = match cleanup.first {
        Some((step, status)) => (status, format!(r#","failed_step":"{step}""#)),
        None => (0, String::new()),
    };
    println!(
        concat!(
            r#"{{"passed":{},"rc_teardown":{}{},"device_bufs_total":{},"waves":{},"#,
            r#""simultaneous_contexts":{},"total_contexts":{},"#,
            r#""simultaneous_streams":{},"total_streams":{},"#,
            r#""simultaneous_events":{},"total_events":{},"digest":"0x{:016x}"}}"#,
        ),
        status == 0,
        status,
        failure,
        BUFFERS,
        WAVES,
        CONTEXTS,
        WAVES * CONTEXTS,
        CONTEXTS * STREAMS,
        WAVES * CONTEXTS * STREAMS,
        CONTEXTS * EVENTS,
        WAVES * CONTEXTS * EVENTS,
        digest,
    );
    Ok(if status == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    scale_main(|lib| Ok((Runtime::load(lib)?, Events::load(lib)?)), run)
}
