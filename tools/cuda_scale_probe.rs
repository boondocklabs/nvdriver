// SPDX-License-Identifier: MIT
//! The identical scale kernel and the shared context-wave workload.

use crate::cuda_stress_probe::*;
use std::{ffi::CStr, ptr};

pub const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry scale_xform(
    .param .u64 buf_ptr,
    .param .u32 xor_mask,
    .param .u32 add_val,
    .param .u32 count
) {
    .reg .u32 %r<10>;
    .reg .u64 %rd<4>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE;
    ld.param.u64 %rd1, [buf_ptr];
    ld.param.u32 %r6, [xor_mask];
    ld.param.u32 %r7, [add_val];
    mul.wide.u32 %rd2, %r4, 4;
    add.u64 %rd3, %rd1, %rd2;
    ld.global.u32 %r8, [%rd3];
    xor.b32 %r9, %r8, %r6;
    add.u32 %r9, %r9, %r7;
    st.global.u32 [%rd3], %r9;
DONE:
    ret;
}
";
pub const NAME: &CStr = c"scale_xform";

pub fn device_input(index: usize, word: usize) -> u32 {
    (index as u32).wrapping_mul(2654435761) ^ (word as u32).wrapping_mul(2246822519)
}

pub fn transform(input: u32, mask: u32, add: u32) -> u32 {
    (input ^ mask).wrapping_add(add)
}

pub fn launch(
    runtime: &Runtime,
    function: Function,
    mut buffer: DevicePtr,
    mut mask: u32,
    mut add: u32,
    mut words: u32,
    stream: Stream,
) -> Status {
    let mut args = [
        argument(&mut buffer),
        argument(&mut mask),
        argument(&mut add),
        argument(&mut words),
    ];
    runtime.launch_1d(function, words, stream, &mut args)
}

pub fn mismatch(words: &[u32], expected: impl Fn(usize) -> u32) -> Option<(usize, u32, u32)> {
    words
        .iter()
        .copied()
        .enumerate()
        .find_map(|(index, actual)| {
            let expected = expected(index);
            (expected != actual).then_some((index, actual, expected))
        })
}

pub struct WaveSteps {
    pub open: [&'static str; 3],
    pub allocate: &'static str,
    pub upload: &'static str,
    pub stream_create: &'static str,
    pub event_create: &'static str,
    pub launch_ctx: &'static str,
    pub record_start: &'static str,
    pub launch: &'static str,
    pub record_end: &'static str,
    pub verify_ctx: &'static str,
    pub event_sync: &'static str,
    pub stream_sync: &'static str,
    pub download: &'static str,
    pub verify: &'static str,
    pub cleanup_ctx: &'static str,
    pub free: &'static str,
    pub event_destroy: &'static str,
    pub stream_destroy: &'static str,
    pub close: [&'static str; 2],
}

macro_rules! wave_steps {
    ($prefix:literal, $last_event:literal) => {
        WaveSteps {
            open: [
                concat!($prefix, "_ctx_create"),
                concat!($prefix, "_mod_load"),
                concat!($prefix, "_get_fn"),
            ],
            allocate: concat!($prefix, "_alloc"),
            upload: concat!($prefix, "_htod"),
            stream_create: concat!($prefix, "_stream_create"),
            event_create: concat!($prefix, "_event_create"),
            launch_ctx: concat!($prefix, "_launch_ctx"),
            record_start: concat!($prefix, "_ev0"),
            launch: concat!($prefix, "_launch"),
            record_end: concat!($prefix, $last_event),
            verify_ctx: concat!($prefix, "_verify_ctx"),
            event_sync: concat!($prefix, "_ev_sync"),
            stream_sync: concat!($prefix, "_stream_sync"),
            download: concat!($prefix, "_dtoh"),
            verify: concat!($prefix, "_verify"),
            cleanup_ctx: concat!($prefix, "_cleanup_ctx"),
            free: concat!($prefix, "_free"),
            event_destroy: concat!($prefix, "_ev_destroy"),
            stream_destroy: concat!($prefix, "_stream_destroy"),
            close: [
                concat!($prefix, "_mod_unload"),
                concat!($prefix, "_ctx_destroy"),
            ],
        }
    };
}
pub(crate) use wave_steps;

/// Keep the first cleanup error while releasing independent CUDA objects.
#[derive(Default)]
pub struct Teardown {
    pub first: Option<(&'static str, Status)>,
    pub stop_on_failure: bool,
    pub waves_started: usize,
}

impl Teardown {
    pub fn record(&mut self, step: &'static str, status: Status) {
        if status != 0 {
            eprintln!("FAIL {step}: CUresult={status}");
            self.first.get_or_insert((step, status));
        }
    }

    pub fn close(
        &mut self,
        runtime: &Runtime,
        kernel: Kernel,
        current: bool,
        steps: [&'static str; 2],
    ) {
        // Unloading needs the matching current context. Destruction takes
        // the explicit handle even when that context could not be selected.
        if current {
            self.record(steps[0], unsafe { (runtime.module_unload)(kernel.module) });
        }
        self.record(steps[1], unsafe {
            (runtime.context_destroy)(kernel.context)
        });
    }
}

pub struct WaveConfig {
    pub waves: usize,
    pub last_event: usize,
    pub select_stream: fn(usize) -> usize,
    pub steps: WaveSteps,
}

struct WaveContext<const STREAMS: usize, const EVENTS: usize> {
    kernel: Kernel,
    streams: [Stream; STREAMS],
    events: [Event; EVENTS],
    address: DevicePtr,
}

pub fn run_waves<
    const CONTEXTS: usize,
    const STREAMS: usize,
    const EVENTS: usize,
    const WORDS: usize,
>(
    config: WaveConfig,
    runtime: &Runtime,
    events: &Events,
    devices: &[Device],
    mut digest: u64,
    cleanup: &mut Teardown,
) -> Result<u64, Failure> {
    let steps = &config.steps;
    let mut input = [0u32; WORDS];
    let mut output = [0u32; WORDS];
    for wave in 0..config.waves {
        if cleanup.stop_on_failure && cleanup.first.is_some() {
            break;
        }
        cleanup.waves_started += 1;
        let mut contexts = Vec::<WaveContext<STREAMS, EVENTS>>::with_capacity(CONTEXTS);
        for index in 0..CONTEXTS {
            let number = wave * CONTEXTS + index;
            let kernel = Kernel::open(
                runtime,
                devices[index % devices.len()],
                PTX,
                NAME,
                steps.open,
            )?;
            let mut streams = [ptr::null_mut(); STREAMS];
            for stream in &mut streams {
                check(steps.stream_create, unsafe {
                    (events.stream_create)(stream, 0)
                })?;
            }
            let mut handles = [ptr::null_mut(); EVENTS];
            for event in &mut handles {
                check(steps.event_create, unsafe { (events.create)(event, 0) })?;
            }
            let address = runtime.allocate(size_of_val(&input), steps.allocate)?;
            for (index, word) in input.iter_mut().enumerate() {
                *word = wave_input(number, index);
            }
            runtime.upload_words(address, &input, steps.upload)?;
            contexts.push(WaveContext {
                kernel,
                streams,
                events: handles,
                address,
            });
        }
        for (index, context) in contexts.iter().enumerate() {
            let number = wave * CONTEXTS + index;
            let stream = context.streams[(config.select_stream)(number)];
            runtime.set_current(context.kernel.context, steps.launch_ctx)?;
            check(steps.record_start, unsafe {
                (events.record)(context.events[0], stream)
            })?;
            let (mask, add) = wave_transform(number);
            check(
                steps.launch,
                launch(
                    runtime,
                    context.kernel.function,
                    context.address,
                    mask,
                    add,
                    WORDS as u32,
                    stream,
                ),
            )?;
            check(steps.record_end, unsafe {
                (events.record)(context.events[config.last_event], stream)
            })?;
        }
        for (index, context) in contexts.iter().enumerate() {
            let number = wave * CONTEXTS + index;
            let stream = context.streams[(config.select_stream)(number)];
            runtime.set_current(context.kernel.context, steps.verify_ctx)?;
            check(steps.event_sync, unsafe {
                (events.sync)(context.events[config.last_event])
            })?;
            check(steps.stream_sync, unsafe { (events.stream_sync)(stream) })?;
            runtime.download_words(&mut output, context.address, steps.download)?;
            let (mask, add) = wave_transform(number);
            if let Some((word, actual, expected)) = mismatch(&output, |word| {
                transform(wave_input(number, word), mask, add)
            }) {
                return Err(Failure::Verify {
                    step: steps.verify,
                    message: format!("{} mismatch wave={wave} ctx={number} word={word} got=0x{actual:08x} exp=0x{expected:08x}",
                        steps.verify.strip_suffix("_verify").expect("wave verification step")),
                });
            }
            digest = hash_ends(digest, &output);
        }
        for context in contexts {
            let status = unsafe { (runtime.context_current)(context.kernel.context) };
            cleanup.record(steps.cleanup_ctx, status);
            if status == 0 {
                cleanup.record(steps.free, unsafe { (runtime.free)(context.address) });
                for event in context.events {
                    cleanup.record(steps.event_destroy, unsafe { (events.destroy)(event) });
                }
                for stream in context.streams {
                    cleanup.record(steps.stream_destroy, unsafe {
                        (events.stream_destroy)(stream)
                    });
                }
            }
            cleanup.close(runtime, context.kernel, status == 0, steps.close);
        }
    }
    Ok(digest)
}

fn wave_input(number: usize, word: usize) -> u32 {
    0xCAFE0000 ^ ((number as u32) << 10) ^ word as u32
}

fn wave_transform(number: usize) -> (u32, u32) {
    (0x3C3CC3C3 ^ number as u32, (number * 13 + 5) as u32)
}
