// SPDX-License-Identifier: MIT
//! Concurrent CUDA primary-context stress, cross-thread events, and context teardown.
//! Build: rustc --edition=2024 -O tools/cuda_mt_stress_parity.rs -o target/hardware-hello/cuda-mt-stress-parity

mod cuda_stress_probe;
mod cuda_uvm_probe;

use cuda_stress_probe::{
    argument, hash_bytes, open_library, report_loader_error, Event, HASH_OFFSET,
};
use cuda_uvm_probe::{
    entry_points, Context, Device, DevicePtr, Function, Library, Module, Status, Stream,
};
use std::{
    ffi::{c_void, CStr},
    process::ExitCode,
    ptr, slice,
    sync::{mpsc, Condvar, Mutex},
    thread,
};

const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry vec_xform_inplace(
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
    @%p1 bra DONE1;
    ld.param.u64 %rd1, [buf_ptr];
    ld.param.u32 %r6, [xor_mask];
    ld.param.u32 %r7, [add_val];
    mul.wide.u32 %rd2, %r4, 4;
    add.u64 %rd3, %rd1, %rd2;
    ld.global.u32 %r8, [%rd3];
    xor.b32 %r9, %r8, %r6;
    add.u32 %r9, %r9, %r7;
    st.global.u32 [%rd3], %r9;
DONE1:
    ret;
}

.visible .entry vec_prod_mix(
    .param .u64 in_ptr,
    .param .u64 out_ptr,
    .param .u32 rounds,
    .param .u32 count
) {
    .reg .u32 %r<12>;
    .reg .u64 %rd<6>;
    .reg .pred %p<3>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE2;
    ld.param.u64 %rd1, [in_ptr];
    ld.param.u64 %rd2, [out_ptr];
    ld.param.u32 %r6, [rounds];
    mul.wide.u32 %rd3, %r4, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r7, [%rd4];
    mul.lo.u32 %r8, %r4, 2654435761;
    mov.u32 %r9, 0;
LOOP2:
    setp.ge.u32 %p2, %r9, %r6;
    @%p2 bra STORE2;
    xor.b32 %r7, %r7, 1513920023;
    add.u32 %r7, %r7, %r8;
    add.u32 %r9, %r9, 1;
    bra LOOP2;
STORE2:
    st.global.u32 [%rd5], %r7;
DONE2:
    ret;
}

.visible .entry vec_cons_mix(
    .param .u64 in_ptr,
    .param .u64 out_ptr,
    .param .u32 add_val,
    .param .u32 count
) {
    .reg .u32 %r<11>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE3;
    ld.param.u64 %rd1, [in_ptr];
    ld.param.u64 %rd2, [out_ptr];
    ld.param.u32 %r6, [add_val];
    mul.wide.u32 %rd3, %r4, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r7, [%rd4];
    xor.b32 %r8, %r7, 2781047272;
    add.u32 %r8, %r8, %r6;
    mul.lo.u32 %r9, %r4, 2246822519;
    xor.b32 %r10, %r8, %r9;
    st.global.u32 [%rd5], %r10;
DONE3:
    ret;
}
";

entry_points! {
    Api {
        init: fn(u32) = c"cuInit";
        count: fn(*mut i32) = c"cuDeviceGetCount";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        retain: fn(*mut Context, Device) = c"cuDevicePrimaryCtxRetain";
        release: fn(Device) = c"cuDevicePrimaryCtxRelease_v2";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
        current: fn(Context) = c"cuCtxSetCurrent";
        synchronize: fn() = c"cuCtxSynchronize";
        module: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        function: fn(*mut Function, Module, *const std::ffi::c_char) = c"cuModuleGetFunction";
        unload: fn(Module) = c"cuModuleUnload";
        alloc: fn(*mut DevicePtr, usize) = c"cuMemAlloc_v2";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        alloc_host: fn(*mut *mut c_void, usize) = c"cuMemAllocHost_v2";
        free_host: fn(*mut c_void) = c"cuMemFreeHost";
        memset: fn(DevicePtr, u32, usize) = c"cuMemsetD32_v2";
        upload_async: fn(DevicePtr, *const c_void, usize, Stream) = c"cuMemcpyHtoDAsync_v2";
        download_async: fn(*mut c_void, DevicePtr, usize, Stream) = c"cuMemcpyDtoHAsync_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        stream_create: fn(*mut Stream, u32) = c"cuStreamCreate";
        stream_sync: fn(Stream) = c"cuStreamSynchronize";
        stream_wait: fn(Stream, Event, u32) = c"cuStreamWaitEvent";
        stream_drop: fn(Stream) = c"cuStreamDestroy_v2";
        event_create: fn(*mut Event, u32) = c"cuEventCreate";
        event_record: fn(Event, Stream) = c"cuEventRecord";
        event_sync: fn(Event) = c"cuEventSynchronize";
        event_drop: fn(Event) = c"cuEventDestroy_v2";
        launch: fn(Function, u32, u32, u32, u32, u32, u32, u32, Stream, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
    }
}

const THREADS: usize = 4;
const ITERATIONS: u32 = 16;
const TEST_BYTES: usize = 64 * 1024;
const TEST_WORDS: u32 = (TEST_BYTES / size_of::<u32>()) as u32;
const PC_ROUNDS: u32 = 64;
const PC_ADD: u32 = 0x07654321;
const CYCLES: u32 = 8;
const CYCLE_BYTES: usize = 4 * 1024 * 1024;
const CYCLE_WORDS: u32 = (CYCLE_BYTES / size_of::<u32>()) as u32;
const CYCLE_INIT: u32 = 0xcafebabe;
const CYCLE_XOR: u32 = 0x55aa33cc;
const CYCLE_ADD: u32 = 0x01020304;

struct Failure {
    rc: Status,
    step: String,
}

impl Failure {
    fn step(step: &str, rc: Status) -> Self {
        Self {
            rc,
            step: step.into(),
        }
    }
}

fn check(rc: Status, step: &str) -> Result<(), Failure> {
    if rc == 0 {
        Ok(())
    } else {
        Err(Failure::step(step, rc))
    }
}

fn hash_words(hash: u64, words: &[u32]) -> u64 {
    hash_bytes(hash, words.iter().flat_map(|word| word.to_ne_bytes()))
}

fn verify(words: &[u32], expected: impl Fn(u32) -> u32) -> Result<(), Failure> {
    for (index, &word) in words.iter().enumerate() {
        let target = expected(index as u32);
        if word != target {
            return Err(Failure {
                rc: -1,
                step: format!("mismatch_idx_{index}_got_0x{word:08x}_exp_0x{target:08x}"),
            });
        }
    }
    Ok(())
}

fn launch(
    api: &Api,
    function: Function,
    words: u32,
    stream: Stream,
    args: &mut [*mut c_void],
) -> Status {
    unsafe {
        (api.launch)(
            function,
            words.div_ceil(256),
            1,
            1,
            256,
            1,
            1,
            0,
            stream,
            args.as_mut_ptr(),
            ptr::null_mut(),
        )
    }
}

struct DeviceBuffer<'a> {
    api: &'a Api,
    address: Option<DevicePtr>,
}

impl<'a> DeviceBuffer<'a> {
    fn new(api: &'a Api, bytes: usize) -> Result<Self, Failure> {
        let mut address = 0;
        check(unsafe { (api.alloc)(&mut address, bytes) }, "cuMemAlloc")?;
        Ok(Self {
            api,
            address: Some(address),
        })
    }
    fn addr(&self) -> DevicePtr {
        self.address.unwrap_or(0)
    }
    fn release(&mut self) -> Status {
        self.address
            .take()
            .map_or(0, |address| unsafe { (self.api.free)(address) })
    }
}

impl Drop for DeviceBuffer<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

struct HostBuffer<'a> {
    api: &'a Api,
    base: *mut c_void,
}

impl<'a> HostBuffer<'a> {
    fn new(api: &'a Api) -> Result<Self, Failure> {
        let mut base = ptr::null_mut();
        check(
            unsafe { (api.alloc_host)(&mut base, TEST_BYTES) },
            "cuMemAllocHost",
        )?;
        Ok(Self { api, base })
    }
    unsafe fn write(&self, value: impl Fn(u32) -> u32) {
        for index in 0..TEST_WORDS {
            unsafe {
                self.base
                    .cast::<u32>()
                    .add(index as usize)
                    .write(value(index))
            };
        }
    }
    unsafe fn initialized_words(&self) -> &[u32] {
        unsafe { slice::from_raw_parts(self.base.cast::<u32>(), TEST_WORDS as usize) }
    }
    fn release(&mut self) -> Status {
        let base = std::mem::replace(&mut self.base, ptr::null_mut());
        if base.is_null() {
            0
        } else {
            unsafe { (self.api.free_host)(base) }
        }
    }
}

impl Drop for HostBuffer<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

struct ThreadStream<'a> {
    api: &'a Api,
    stream: Stream,
    event: Event,
}

impl<'a> ThreadStream<'a> {
    fn open(api: &'a Api, context: Context) -> Result<Self, Failure> {
        check(unsafe { (api.current)(context) }, "cuCtxSetCurrent")?;
        let mut stream = ptr::null_mut();
        check(
            unsafe { (api.stream_create)(&mut stream, 0) },
            "cuStreamCreate",
        )?;
        let mut resources = Self {
            api,
            stream,
            event: ptr::null_mut(),
        };
        let mut event = ptr::null_mut();
        check(
            unsafe { (api.event_create)(&mut event, 0) },
            "cuEventCreate",
        )?;
        resources.event = event;
        Ok(resources)
    }
}

fn release_handle<T>(value: &mut *mut T, release: impl FnOnce(*mut T) -> Status) -> Status {
    let handle = std::mem::replace(value, ptr::null_mut());
    if handle.is_null() {
        0
    } else {
        release(handle)
    }
}

impl ThreadStream<'_> {
    fn finish(&mut self) -> Result<(), Failure> {
        // Evaluate both releases even when the first fails.
        unsafe {
            check(
                release_handle(&mut self.event, |e| (self.api.event_drop)(e)),
                "cuEventDestroy",
            )
            .and(check(
                release_handle(&mut self.stream, |s| (self.api.stream_drop)(s)),
                "cuStreamDestroy",
            ))
        }
    }
}

impl Drop for ThreadStream<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(Default)]
struct WorkerResult {
    ok: bool,
    iter: i32,
    rc: Status,
    step: String,
    digest: u64,
}

impl WorkerResult {
    fn failure(iter: i32, failure: Failure) -> Self {
        Self {
            ok: false,
            iter,
            digest: HASH_OFFSET,
            rc: failure.rc,
            step: failure.step,
        }
    }
}

#[derive(Default)]
struct Gate {
    state: Mutex<(usize, bool)>,
    changed: Condvar,
}

impl Gate {
    fn arrive(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        state.0 += 1;
        if state.0 >= THREADS {
            self.changed.notify_all();
        }
        let state = self
            .changed
            .wait_while(state, |state| state.0 < THREADS && !state.1)
            .unwrap();
        !state.1
    }
    fn abort(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}

struct Primary<'a> {
    api: &'a Api,
    device: Device,
    context: Context,
    module: Module,
    transform: Function,
    producer: Function,
    consumer: Function,
}

// The CUDA primary context and module functions can be used on several host
// threads. Each worker makes the context current before issuing driver calls.
unsafe impl Sync for Primary<'_> {}

impl<'a> Primary<'a> {
    fn open(api: &'a Api, device: Device) -> Result<Self, Status> {
        let mut resources = Self {
            api,
            device,
            context: ptr::null_mut(),
            module: ptr::null_mut(),
            transform: ptr::null_mut(),
            producer: ptr::null_mut(),
            consumer: ptr::null_mut(),
        };
        let setup = unsafe {
            status_only((api.retain)(&mut resources.context, device))
                .and_then(|()| status_only((api.current)(resources.context)))
                .and_then(|()| {
                    status_only((api.module)(&mut resources.module, PTX.as_ptr().cast()))
                })
                .and_then(|()| {
                    status_only((api.function)(
                        &mut resources.transform,
                        resources.module,
                        c"vec_xform_inplace".as_ptr(),
                    ))
                })
                .and_then(|()| {
                    status_only((api.function)(
                        &mut resources.producer,
                        resources.module,
                        c"vec_prod_mix".as_ptr(),
                    ))
                })
                .and_then(|()| {
                    status_only((api.function)(
                        &mut resources.consumer,
                        resources.module,
                        c"vec_cons_mix".as_ptr(),
                    ))
                })
        };
        setup.map(|()| resources)
    }
}

impl Primary<'_> {
    fn finish(&mut self) -> Result<(), Failure> {
        unsafe {
            check(
                release_handle(&mut self.module, |m| (self.api.unload)(m)),
                "cuModuleUnload",
            )
            .and(check(
                release_handle(&mut self.context, |_| (self.api.release)(self.device)),
                "cuDevicePrimaryCtxRelease",
            ))
        }
    }
}

impl Drop for Primary<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn status_only(rc: Status) -> Result<(), Status> {
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

fn mt_iteration(
    primary: &Primary<'_>,
    resources: &ThreadStream<'_>,
    tid: u32,
    iter: u32,
    hash: u64,
) -> Result<u64, Failure> {
    let api = primary.api;
    let stream = resources.stream;
    let event = resources.event;
    let mut device = DeviceBuffer::new(api, TEST_BYTES)?;
    let mut host = HostBuffer::new(api)?;
    let seed = 0x10000000 * (tid + 1) + 0x00010001 * (iter + 1);
    let input = |index: u32| seed ^ index.wrapping_mul(2654435761);
    // This iteration exclusively owns the pinned host buffer.
    unsafe { host.write(input) };
    let (mut address, mut mask, mut add, mut count) = (
        device.addr(),
        0xa5a50000 ^ (tid << 8) ^ iter,
        0x0013579b + tid * 97 + iter * 13,
        TEST_WORDS,
    );
    unsafe {
        check(
            (api.upload_async)(address, host.base, TEST_BYTES, stream),
            "cuMemcpyHtoDAsync",
        )?;
        check(
            launch(
                api,
                primary.transform,
                count,
                stream,
                &mut [
                    argument(&mut address),
                    argument(&mut mask),
                    argument(&mut add),
                    argument(&mut count),
                ],
            ),
            "cuLaunchKernel",
        )?;
        check(
            (api.download_async)(host.base, address, TEST_BYTES, stream),
            "cuMemcpyDtoHAsync",
        )?;
        check((api.event_record)(event, stream), "cuEventRecord")?;
        check((api.event_sync)(event), "cuEventSynchronize")?;
        let output = host.initialized_words();
        verify(output, |i| (input(i) ^ mask).wrapping_add(add))?;
        let hash = hash_words(hash, output);
        check(device.release(), "cuMemFree")?;
        check(host.release(), "cuMemFreeHost")?;
        Ok(hash)
    }
}

fn mt_worker(primary: &Primary<'_>, gate: &Gate, tid: u32) -> WorkerResult {
    let resources = ThreadStream::open(primary.api, primary.context);
    let arrived = gate.arrive();
    let mut resources = match resources {
        Ok(resources) => resources,
        Err(failure) => return WorkerResult::failure(-1, failure),
    };
    if !arrived {
        return WorkerResult::failure(-1, Failure::step("gate_aborted", -1));
    }
    let mut digest = HASH_OFFSET;
    for iter in 0..ITERATIONS {
        match mt_iteration(primary, &resources, tid, iter, digest) {
            Ok(hash) => digest = hash,
            Err(failure) => return WorkerResult::failure(iter as i32, failure),
        }
    }
    if let Err(failure) = resources.finish() {
        return WorkerResult::failure(-1, failure);
    }
    WorkerResult {
        ok: true,
        iter: -1,
        digest,
        ..Default::default()
    }
}

fn thread_stress(primary: &Primary<'_>) -> [WorkerResult; THREADS] {
    let gate = Gate::default();
    thread::scope(|scope| {
        let mut results = std::array::from_fn(|_| WorkerResult::default());
        let mut workers = Vec::with_capacity(THREADS);
        for (tid, result) in results.iter_mut().enumerate() {
            let gate = &gate;
            match thread::Builder::new()
                .spawn_scoped(scope, move || mt_worker(primary, gate, tid as u32))
            {
                Ok(worker) => workers.push(worker),
                Err(error) => {
                    result.rc = error.raw_os_error().unwrap_or(-1);
                    result.step = "pthread_create".into();
                    gate.abort();
                    break;
                }
            }
        }
        for (index, worker) in workers.into_iter().enumerate() {
            results[index] = worker.join().expect("CUDA stress worker panicked");
        }
        results
    })
}

#[derive(Default)]
struct ProducerResult {
    ok: bool,
    digest: u64,
    error: String,
}

struct ProducerConsumer<'a> {
    primary: &'a Primary<'a>,
    a: Stream,
    b: Stream,
    event: Event,
    input: Option<DeviceBuffer<'a>>,
    intermediate: Option<DeviceBuffer<'a>>,
    output: Option<DeviceBuffer<'a>>,
    host_input: Option<HostBuffer<'a>>,
    host_output: Option<HostBuffer<'a>>,
}

// Each worker has exclusive access to its own pinned host buffer. GPU access
// to the intermediate device buffer is ordered by the producer's CUDA event.
unsafe impl Sync for ProducerConsumer<'_> {}

impl<'a> ProducerConsumer<'a> {
    fn setup(primary: &'a Primary<'a>) -> Result<Self, Failure> {
        let api = primary.api;
        let mut job = Self {
            primary,
            a: ptr::null_mut(),
            b: ptr::null_mut(),
            event: ptr::null_mut(),
            input: None,
            intermediate: None,
            output: None,
            host_input: None,
            host_output: None,
        };
        unsafe {
            check((api.stream_create)(&mut job.a, 0), "cuStreamCreate")?;
            check((api.stream_create)(&mut job.b, 0), "cuStreamCreate")?;
            check((api.event_create)(&mut job.event, 0), "cuEventCreate")?;
        }
        job.input = Some(DeviceBuffer::new(api, TEST_BYTES)?);
        job.intermediate = Some(DeviceBuffer::new(api, TEST_BYTES)?);
        job.output = Some(DeviceBuffer::new(api, TEST_BYTES)?);
        job.host_input = Some(HostBuffer::new(api)?);
        job.host_output = Some(HostBuffer::new(api)?);
        Ok(job)
    }

    fn produce(&self) -> Result<(), Failure> {
        let api = self.primary.api;
        let mut source = self.input.as_ref().unwrap().addr();
        let mut target = self.intermediate.as_ref().unwrap().addr();
        let storage = self.host_input.as_ref().unwrap();
        let mut rounds = PC_ROUNDS;
        let mut count = TEST_WORDS;
        unsafe {
            check((api.current)(self.primary.context), "cuCtxSetCurrent")?;
            storage.write(|i| 0x31415926 ^ i.wrapping_mul(1597334677));
            check(
                (api.upload_async)(source, storage.base, TEST_BYTES, self.a),
                "cuMemcpyHtoDAsync",
            )?;
            check(
                launch(
                    api,
                    self.primary.producer,
                    count,
                    self.a,
                    &mut [
                        argument(&mut source),
                        argument(&mut target),
                        argument(&mut rounds),
                        argument(&mut count),
                    ],
                ),
                "cuLaunchKernel_prod",
            )?;
            check((api.event_record)(self.event, self.a), "cuEventRecord")
        }
    }

    fn consume(&self, producer: mpsc::Receiver<bool>) -> Result<u64, Failure> {
        let api = self.primary.api;
        let mut source = self.intermediate.as_ref().unwrap().addr();
        let mut target = self.output.as_ref().unwrap().addr();
        let storage = self.host_output.as_ref().unwrap();
        let mut add = PC_ADD;
        let mut count = TEST_WORDS;
        unsafe {
            check((api.current)(self.primary.context), "cuCtxSetCurrent")?;
            if !producer.recv().unwrap_or(false) {
                return Err(Failure::step("producer_failed", -1));
            }
            check(
                (api.stream_wait)(self.b, self.event, 0),
                "cuStreamWaitEvent",
            )?;
            check(
                launch(
                    api,
                    self.primary.consumer,
                    count,
                    self.b,
                    &mut [
                        argument(&mut source),
                        argument(&mut target),
                        argument(&mut add),
                        argument(&mut count),
                    ],
                ),
                "cuLaunchKernel_cons",
            )?;
            check(
                (api.download_async)(storage.base, target, TEST_BYTES, self.b),
                "cuMemcpyDtoHAsync",
            )?;
            check((api.stream_sync)(self.b), "cuStreamSynchronize")?;
            let output = storage.initialized_words();
            verify(output, |i| {
                let mut value = 0x31415926 ^ i.wrapping_mul(1597334677);
                let step = i.wrapping_mul(2654435761);
                for _ in 0..PC_ROUNDS {
                    value = (value ^ 0x5a3c9617).wrapping_add(step);
                }
                (value ^ 0xa5c369e8).wrapping_add(PC_ADD) ^ i.wrapping_mul(2246822519)
            })?;
            Ok(hash_words(HASH_OFFSET, output))
        }
    }

    fn run(&self) -> ProducerResult {
        thread::scope(|scope| {
            let (send, receive) = mpsc::channel();
            let consumer =
                match thread::Builder::new().spawn_scoped(scope, move || self.consume(receive)) {
                    Ok(handle) => handle,
                    Err(error) => {
                        return ProducerResult {
                            error: format!(
                                "pthread_create_consumer={}",
                                error.raw_os_error().unwrap_or(-1)
                            ),
                            ..Default::default()
                        }
                    }
                };
            let producer = match thread::Builder::new().spawn_scoped(scope, move || {
                let result = self.produce();
                let _ = send.send(result.is_ok());
                result
            }) {
                Ok(handle) => handle,
                Err(error) => {
                    // The failed spawn drops the sender and wakes the consumer.
                    let _ = consumer.join();
                    return ProducerResult {
                        error: format!(
                            "pthread_create_producer={}",
                            error.raw_os_error().unwrap_or(-1)
                        ),
                        ..Default::default()
                    };
                }
            };
            let produced = producer.join().expect("CUDA producer panicked");
            let consumed = consumer.join().expect("CUDA consumer panicked");
            let sync = unsafe { (self.primary.api.stream_sync)(self.a) };
            let prod_ok = produced.is_ok();
            let cons_ok = consumed.is_ok();
            if let (true, Ok(digest)) = (prod_ok, &consumed) {
                if sync != 0 {
                    return ProducerResult {
                        error: format!("stream_a_sync_rc={sync}"),
                        ..Default::default()
                    };
                }
                return ProducerResult {
                    ok: true,
                    digest: *digest,
                    error: String::new(),
                };
            }
            let prod = produced.err().unwrap_or_else(|| Failure::step("", 0));
            let cons = consumed.err().unwrap_or_else(|| Failure::step("", 0));
            ProducerResult {
                error: format!(
                    "prod_ok={}({}:{}) cons_ok={}({}:{})",
                    u8::from(prod_ok),
                    prod.step,
                    prod.rc,
                    u8::from(cons_ok),
                    cons.step,
                    cons.rc
                ),
                ..Default::default()
            }
        })
    }
}

impl ProducerConsumer<'_> {
    fn finish(&mut self) -> Result<(), Failure> {
        let api = self.primary.api;
        // The threads have both joined. Keep the first failure, but release
        // every resource acquired during setup, including on partial setup.
        let mut result = Ok(());
        let mut record = |rc, step| {
            if result.is_ok() {
                result = check(rc, step)
            }
        };
        if let Some(mut out) = self.host_output.take() {
            record(out.release(), "cuMemFreeHost_out");
        }
        if let Some(mut input) = self.host_input.take() {
            record(input.release(), "cuMemFreeHost_in");
        }
        if let Some(mut out) = self.output.take() {
            record(out.release(), "cuMemFree_out");
        }
        if let Some(mut mid) = self.intermediate.take() {
            record(mid.release(), "cuMemFree_mid");
        }
        if let Some(mut input) = self.input.take() {
            record(input.release(), "cuMemFree_in");
        }
        unsafe {
            record(
                release_handle(&mut self.event, |e| (api.event_drop)(e)),
                "cuEventDestroy",
            );
            record(
                release_handle(&mut self.b, |s| (api.stream_drop)(s)),
                "cuStreamDestroy_b",
            );
            record(
                release_handle(&mut self.a, |s| (api.stream_drop)(s)),
                "cuStreamDestroy_a",
            );
        }
        result
    }
}

impl Drop for ProducerConsumer<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

struct PrivateContext<'a> {
    api: &'a Api,
    context: Option<Context>,
    module: Option<Module>,
}

impl PrivateContext<'_> {
    fn unload(&mut self) -> Status {
        self.module
            .take()
            .map_or(0, |module| unsafe { (self.api.unload)(module) })
    }
    fn destroy(&mut self) -> Status {
        self.context
            .take()
            .map_or(0, |context| unsafe { (self.api.destroy)(context) })
    }
}

impl Drop for PrivateContext<'_> {
    fn drop(&mut self) {
        self.unload();
        self.destroy();
    }
}

#[derive(Default)]
struct CycleReport {
    ok: bool,
    count: u32,
    digest: u64,
    error: String,
}

fn context_cycle(
    api: &Api,
    device: Device,
    host: &mut [u32],
    reference: Option<u64>,
) -> Result<u64, Failure> {
    let mut cycle = PrivateContext {
        api,
        context: None,
        module: None,
    };
    let (mut context, mut module, mut function) =
        (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    unsafe {
        check((api.create)(&mut context, 0, device), "cuCtxCreate")?;
        cycle.context = Some(context);
        check(
            (api.module)(&mut module, PTX.as_ptr().cast()),
            "cuModuleLoadData",
        )?;
        cycle.module = Some(module);
        check(
            (api.function)(&mut function, module, c"vec_xform_inplace".as_ptr()),
            "cuModuleGetFunction",
        )?;
        let mut buffer = DeviceBuffer::new(api, CYCLE_BYTES)?;
        let (mut address, mut mask, mut add, mut count) =
            (buffer.addr(), CYCLE_XOR, CYCLE_ADD, CYCLE_WORDS);
        check(
            (api.memset)(address, CYCLE_INIT, count as usize),
            "cuMemsetD32",
        )?;
        check(
            launch(
                api,
                function,
                count,
                ptr::null_mut(),
                &mut [
                    argument(&mut address),
                    argument(&mut mask),
                    argument(&mut add),
                    argument(&mut count),
                ],
            ),
            "cuLaunchKernel",
        )?;
        host.fill(0);
        check(
            (api.download)(host.as_mut_ptr().cast(), address, CYCLE_BYTES),
            "cuMemcpyDtoH",
        )?;
        verify(host, |_| (CYCLE_INIT ^ CYCLE_XOR).wrapping_add(CYCLE_ADD))?;
        let digest = hash_words(HASH_OFFSET, host);
        if let Some(first) = reference.filter(|&value| value != digest) {
            return Err(Failure {
                rc: -1,
                step: format!("digest_mismatch_0x{digest:016x}_vs_0x{first:016x}"),
            });
        }
        check(buffer.release(), "cuMemFree")?;
        check(cycle.unload(), "cuModuleUnload")?;
        check(cycle.destroy(), "cuCtxDestroy")?;
        Ok(digest)
    }
}

fn context_stress(api: &Api, device: Device) -> CycleReport {
    let mut report = CycleReport::default();
    let mut host = Vec::<u32>::new();
    if host.try_reserve_exact(CYCLE_WORDS as usize).is_err() {
        report.error = "host_malloc_failed".into();
        return report;
    }
    host.resize(CYCLE_WORDS as usize, 0);
    let mut reference = None;
    for cycle in 0..CYCLES {
        match context_cycle(api, device, &mut host, reference) {
            Ok(digest) => {
                reference = Some(digest);
                report.count += 1;
            }
            Err(failure) => {
                report.error = if failure.rc == -1
                    && (failure.step.starts_with("mismatch_")
                        || failure.step.starts_with("digest_"))
                {
                    format!("cycle_{cycle}_{}", failure.step)
                } else {
                    format!("cycle_{cycle}_{}_rc={}", failure.step, failure.rc)
                };
                return report;
            }
        }
    }
    report.ok = true;
    report.digest = reference.unwrap_or(0);
    report
}

fn execute(api: &Api) -> bool {
    // The original loader requires cuCtxSynchronize even though these
    // workloads use events, stream synchronization, and a blocking copy.
    let _ = api.synchronize;
    let init = unsafe { (api.init)(0) };
    let mut device_count = 0;
    let count = if init == 0 {
        unsafe { (api.count)(&mut device_count) }
    } else {
        init
    };
    let mut device = 0;
    let rc_device = if count == 0 && device_count > 0 {
        unsafe { (api.device)(&mut device, 0) }
    } else {
        -1
    };
    let mut workers = std::array::from_fn::<_, THREADS, _>(|_| WorkerResult::default());
    let mut pc = ProducerResult::default();
    let mut cycles = CycleReport::default();
    let mut primary_cleanup_ok = false;
    let mut primary_cleanup_error = None;

    if [init, count, rc_device] == [0; 3] {
        match Primary::open(api, device) {
            Ok(mut primary) => {
                workers = thread_stress(&primary);
                pc = match ProducerConsumer::setup(&primary) {
                    Ok(mut test) => {
                        let mut result = test.run();
                        if let Err(error) = test.finish() {
                            if result.ok {
                                result.ok = false;
                                result.error = format!("{}_rc={}", error.step, error.rc);
                            }
                        }
                        result
                    }
                    Err(failure) => ProducerResult {
                        error: format!("setup_rc={}", failure.rc),
                        ..Default::default()
                    },
                };
                primary_cleanup_error = primary.finish().err();
                primary_cleanup_ok = primary_cleanup_error.is_none();
            }
            Err(rc) => pc.error = format!("primary_ctx_setup_rc={rc}"),
        }
        cycles = context_stress(api, device);
    }
    let mt_ok = workers.iter().all(|worker| worker.ok);
    let passed =
        [init, count, rc_device] == [0; 3] && mt_ok && pc.ok && primary_cleanup_ok && cycles.ok;
    print!(
        concat!(
            r#"{{"passed":{},"rc_init":{},"rc_count":{},"dev_count":{},"mt_stress_ok":{},"#,
            r#""mt_threads":{},"mt_iters_per_thread":{},"thread_digests":["#,
        ),
        passed, init, count, device_count, mt_ok, THREADS, ITERATIONS
    );
    for (index, worker) in workers.iter().enumerate() {
        if index != 0 {
            print!(",");
        }
        print!(r#""0x{:016x}""#, worker.digest);
    }
    print!("],");
    if !mt_ok {
        print!(r#""mt_errors":["#);
        for (tid, worker) in workers.iter().enumerate() {
            if tid != 0 {
                print!(",");
            }
            print!(
                r#"{{"tid":{tid},"ok":{},"iter":{},"rc":{},"step":"{}"}}"#,
                worker.ok, worker.iter, worker.rc, worker.step
            );
        }
        print!("],");
    }
    print!(
        r#""prod_cons_ok":{},"prod_cons_digest":"0x{:016x}","#,
        pc.ok, pc.digest
    );
    if !pc.ok {
        print!(r#""prod_cons_error":"{}","#, pc.error);
    }
    print!(r#""primary_cleanup_ok":{primary_cleanup_ok},"#);
    if let Some(error) = primary_cleanup_error {
        print!(
            r#""primary_cleanup_error":"{}_rc={}","#,
            error.step, error.rc
        );
    }
    print!(
        r#""ctx_cycle_ok":{},"ctx_cycle_count":{},"ctx_cycle_digest":"0x{:016x}""#,
        cycles.ok, cycles.count, cycles.digest
    );
    if !cycles.ok {
        print!(r#","ctx_cycle_error":"{}""#, cycles.error);
    }
    println!("}}");
    passed
}

fn main() -> ExitCode {
    let library = match open_library(false) {
        Ok(library) => library,
        Err(error) => return report_loader_error(error),
    };
    let result = match Api::load(&library) {
        Ok(api) => ExitCode::from(u8::from(!execute(&api))),
        Err(error) => return report_loader_error(error),
    };
    unsafe { library.close() };
    result
}
