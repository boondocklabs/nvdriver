// SPDX-License-Identifier: MIT
//! CUDA multi-GPU peer copies, direct loads and stores, and ring reductions.
//! Build: rustc --edition=2024 -O tools/cuda_multigpu_parity.rs -o target/hardware-hello/cuda-multigpu-parity

mod cuda_stress_probe;
mod cuda_uvm_probe;

use cuda_stress_probe::{argument, hash_bytes, open_library, report_loader_error, HASH_OFFSET};
use cuda_uvm_probe::{entry_points, Context, Device, DevicePtr, Function, Library, Module, Status};
use std::{
    ffi::{c_char, c_void, CStr},
    process::ExitCode,
    ptr,
};

const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry vec_transform(
    .param .u64 in_ptr,
    .param .u64 out_ptr,
    .param .u32 xor_mask,
    .param .u32 add_val,
    .param .u32 count
) {
    .reg .u32 %r<10>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE;
    ld.param.u64 %rd1, [in_ptr];
    ld.param.u64 %rd2, [out_ptr];
    ld.param.u32 %r6, [xor_mask];
    ld.param.u32 %r7, [add_val];
    mul.wide.u32 %rd3, %r4, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r8, [%rd4];
    xor.b32 %r9, %r8, %r6;
    add.u32 %r9, %r9, %r7;
    st.global.u32 [%rd5], %r9;
DONE:
    ret;
}

.visible .entry vec_add(
    .param .u64 acc_ptr,
    .param .u64 src_ptr,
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
    @%p1 bra DONE_ADD;
    ld.param.u64 %rd1, [acc_ptr];
    ld.param.u64 %rd2, [src_ptr];
    mul.wide.u32 %rd3, %r4, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r6, [%rd4];
    ld.global.u32 %r7, [%rd5];
    add.u32 %r8, %r6, %r7;
    st.global.u32 [%rd4], %r8;
DONE_ADD:
    ret;
}

.visible .entry p2p_ring_accum(
    .param .u64 peer_in_ptr,
    .param .u64 local_acc_ptr,
    .param .u64 local_fwd_ptr,
    .param .u32 count
) {
    .reg .u32 %r<9>;
    .reg .u64 %rd<8>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE_P2P;
    ld.param.u64 %rd1, [peer_in_ptr];
    ld.param.u64 %rd2, [local_acc_ptr];
    ld.param.u64 %rd3, [local_fwd_ptr];
    mul.wide.u32 %rd4, %r4, 4;
    add.u64 %rd5, %rd1, %rd4;
    add.u64 %rd6, %rd2, %rd4;
    add.u64 %rd7, %rd3, %rd4;
    ld.global.u32 %r6, [%rd5];
    ld.global.u32 %r7, [%rd6];
    add.u32 %r8, %r7, %r6;
    st.global.u32 [%rd6], %r8;
    st.global.u32 [%rd7], %r6;
DONE_P2P:
    ret;
}

.visible .entry p2p_direct_store(
    .param .u64 local_in_ptr,
    .param .u64 peer_out_ptr,
    .param .u32 count
) {
    .reg .u32 %r<7>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE_STORE;
    ld.param.u64 %rd1, [local_in_ptr];
    ld.param.u64 %rd2, [peer_out_ptr];
    mul.wide.u32 %rd3, %r4, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r6, [%rd4];
    st.global.u32 [%rd5], %r6;
DONE_STORE:
    ret;
}
";

entry_points! {
    Api {
        init: fn(u32) = c"cuInit";
        count: fn(*mut i32) = c"cuDeviceGetCount";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        device_attribute: fn(*mut i32, i32, Device) = c"cuDeviceGetAttribute";
        name: fn(*mut c_char, i32, Device) = c"cuDeviceGetName";
        uuid: fn(*mut [u8; 16], Device) = c"cuDeviceGetUuid";
        total_mem: fn(*mut usize, Device) = c"cuDeviceTotalMem_v2";
        bdf: fn(*mut c_char, i32, Device) = c"cuDeviceGetPCIBusId";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
        current: fn(Context) = c"cuCtxSetCurrent";
        sync: fn() = c"cuCtxSynchronize";
        alloc: fn(*mut DevicePtr, usize) = c"cuMemAlloc_v2";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        upload: fn(DevicePtr, *const c_void, usize) = c"cuMemcpyHtoD_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        copy: fn(DevicePtr, DevicePtr, usize) = c"cuMemcpyDtoD_v2";
        module: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        unload: fn(Module) = c"cuModuleUnload";
        launch: fn(Function, u32, u32, u32, u32, u32, u32, u32, *mut c_void, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
        can_access: fn(*mut i32, Device, Device) = c"cuDeviceCanAccessPeer";
        enable: fn(Context, u32) = c"cuCtxEnablePeerAccess";
        disable: fn(Context) = c"cuCtxDisablePeerAccess";
        peer_copy: fn(DevicePtr, Context, DevicePtr, Context, usize) = c"cuMemcpyPeer";
    }
}

const MAX_GPUS: usize = 16;
const WORDS: usize = 4096;
const BYTES: usize = WORDS * size_of::<u32>();
const MASKS: [u32; 8] = [
    0xa5a55a5a, 0x3c3cc3c3, 0x55aa33cc, 0xf0f00f0f, 0x12345678, 0x9abcdef0, 0xcafebabe, 0xdeadbeef,
];
const OFFSETS: [u32; 8] = [
    0x13579bdf, 0x2468ace0, 0x11223344, 0x55667788, 0x01020304, 0x05060708, 0x090a0b0c, 0x0d0e0f10,
];
const SEEDS: [u32; 8] = [
    2654435761, 2246822519, 3266489917, 668265263, 374761393, 1597334677, 2051212867, 3037000493,
];

fn status(code: Status) -> Result<(), Status> {
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}

fn digest(words: &[u32]) -> u64 {
    hash_bytes(
        HASH_OFFSET,
        words.iter().flat_map(|word| word.to_ne_bytes()),
    )
}

#[derive(Clone, Copy, Default)]
struct Check {
    ok: bool,
    mismatches: usize,
    digest: u64,
}

impl Check {
    fn compare(output: &[u32], expected: &[u32]) -> Self {
        let mismatches = output.iter().zip(expected).filter(|(a, b)| a != b).count();
        Self {
            ok: mismatches == 0,
            mismatches,
            digest: digest(output),
        }
    }
}

struct Gpu {
    device: Device,
    name: [c_char; 128],
    uuid: [u8; 16],
    bdf: [c_char; 32],
    memory: usize,
    context: Context,
    module: Module,
    transform: Function,
    add: Function,
    accum: Function,
    store: Function,
    source: DevicePtr,
    dest: DevicePtr,
    input: Vec<u32>,
    output: Vec<u32>,
    rc_ctx: Status,
    rc_launch: Status,
    result: Check,
}

fn c_text(bytes: &[c_char]) -> String {
    let text: Vec<_> = bytes
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| b as u8)
        .collect();
    String::from_utf8_lossy(&text).into_owned()
}

fn uuid_string(uuid: &[u8; 16]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(36);
    for (index, byte) in uuid.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            result.push('-');
        }
        write!(result, "{byte:02x}").expect("writing to String");
    }
    result
}

impl Gpu {
    fn new(index: usize) -> Self {
        let base = (index as u32 + 1) << 28;
        let seed = SEEDS[index % SEEDS.len()];
        Self {
            device: 0,
            name: [0; 128],
            uuid: [0; 16],
            bdf: [0; 32],
            memory: 0,
            context: ptr::null_mut(),
            module: ptr::null_mut(),
            transform: ptr::null_mut(),
            add: ptr::null_mut(),
            accum: ptr::null_mut(),
            store: ptr::null_mut(),
            source: 0,
            dest: 0,
            input: (0..WORDS as u32)
                .map(|i| base.wrapping_add(i.wrapping_mul(seed)))
                .collect(),
            output: vec![0; WORDS],
            rc_ctx: -1,
            rc_launch: -1,
            result: Check::default(),
        }
    }

    fn enumerate(&mut self, api: &Api, index: usize) -> bool {
        unsafe {
            [
                (api.device)(&mut self.device, index as i32),
                (api.name)(self.name.as_mut_ptr(), self.name.len() as i32, self.device),
                (api.uuid)(&mut self.uuid, self.device),
                (api.total_mem)(&mut self.memory, self.device),
                (api.bdf)(self.bdf.as_mut_ptr(), self.bdf.len() as i32, self.device),
            ] == [0; 5]
                && self.memory > 0
        }
    }

    fn select(&self, api: &Api) -> Result<(), Status> {
        status(unsafe { (api.current)(self.context) })
    }

    fn synchronize(&self, api: &Api) -> Result<(), Status> {
        self.select(api)?;
        status(unsafe { (api.sync)() })
    }

    fn launch_transform(&mut self, api: &Api, index: usize) -> Result<(), Status> {
        self.select(api)?;
        let ptx = cuda_uvm_probe::device_ptx(PTX, self.device, api.device_attribute);
        unsafe {
            status((api.alloc)(&mut self.source, BYTES))?;
            status((api.alloc)(&mut self.dest, BYTES))?;
            status((api.upload)(self.source, self.input.as_ptr().cast(), BYTES))?;
            status((api.module)(&mut self.module, ptx.as_ptr().cast()))?;
            for (symbol, function) in [
                (c"vec_transform", &mut self.transform),
                (c"vec_add", &mut self.add),
                (c"p2p_ring_accum", &mut self.accum),
                (c"p2p_direct_store", &mut self.store),
            ] {
                status((api.function)(function, self.module, symbol.as_ptr()))?;
            }
        }
        let (mut mask, mut offset, mut count) =
            (MASKS[index & 7], OFFSETS[index & 7], WORDS as u32);
        launch(
            api,
            self.transform,
            &mut [
                argument(&mut self.source),
                argument(&mut self.dest),
                argument(&mut mask),
                argument(&mut offset),
                argument(&mut count),
            ],
        )
    }

    fn verify_transform(
        &mut self,
        api: &Api,
        index: usize,
        expected_sum: &mut [u32],
    ) -> Result<(), Status> {
        self.synchronize(api)?;
        status(unsafe { (api.download)(self.output.as_mut_ptr().cast(), self.dest, BYTES) })?;
        let mut bad = 0;
        for ((&input, &actual), sum) in self.input.iter().zip(&self.output).zip(expected_sum) {
            let expected = (input ^ MASKS[index & 7]).wrapping_add(OFFSETS[index & 7]);
            bad += usize::from(actual != expected);
            *sum = sum.wrapping_add(expected);
        }
        self.result = Check {
            ok: bad == 0,
            mismatches: bad,
            digest: digest(&self.output),
        };
        Ok(())
    }

    fn close(&self, api: &Api, teardown: &mut Teardown) {
        if self.context.is_null() {
            return;
        }
        if teardown.select(api, self) {
            teardown.free(api, &[self.source, self.dest]);
            if !self.module.is_null() {
                teardown.record(unsafe { (api.unload)(self.module) });
            }
        }
        teardown.record(unsafe { (api.destroy)(self.context) });
    }
}

#[derive(Default)]
struct Teardown(Status);
impl Teardown {
    fn record(&mut self, error: Status) {
        if self.0 == 0 {
            self.0 = error;
        }
    }

    fn select(&mut self, api: &Api, gpu: &Gpu) -> bool {
        match gpu.select(api) {
            Ok(()) => true,
            Err(rc) => {
                self.record(rc);
                false
            }
        }
    }

    fn free(&mut self, api: &Api, addresses: &[DevicePtr]) {
        for &address in addresses {
            if address != 0 {
                self.record(unsafe { (api.free)(address) });
            }
        }
    }
}

fn launch(api: &Api, kernel: Function, args: &mut [*mut c_void]) -> Result<(), Status> {
    status(unsafe {
        (api.launch)(
            kernel,
            WORDS as u32 / 256,
            1,
            1,
            256,
            1,
            1,
            0,
            ptr::null_mut(),
            args.as_mut_ptr(),
            ptr::null_mut(),
        )
    })
}

#[derive(Default)]
struct Link {
    forward: Direction,
    backward: Direction,
}

#[derive(Clone, Copy)]
struct Direction {
    enable_context_status: Status,
    can_status: Status,
    can: i32,
    enable_status: Status,
    context_status: Status,
    alloc_status: Status,
    copy_status: Status,
    sync_status: Status,
    read_status: Status,
    free_status: Status,
    copy: Check,
}

impl Default for Direction {
    fn default() -> Self {
        Self {
            can_status: -1,
            can: -1,
            enable_status: -1,
            enable_context_status: -1,
            context_status: -1,
            alloc_status: -1,
            copy_status: -1,
            sync_status: -1,
            read_status: -1,
            free_status: -1,
            copy: Check::default(),
        }
    }
}

impl Direction {
    fn query(&mut self, api: &Api, source: &Gpu, target: &Gpu) {
        self.can_status = unsafe { (api.can_access)(&mut self.can, source.device, target.device) };
    }

    fn enable(&mut self, api: &Api, source: &Gpu, target: &Gpu, enabled: &mut bool) {
        if self.can_status != 0 || self.can == 0 {
            return;
        }
        self.enable_status = if *enabled {
            0
        } else {
            self.enable_context_status = source.select(api).err().unwrap_or(0);
            if self.enable_context_status != 0 {
                return;
            }
            unsafe { (api.enable)(target.context, 0) }
        };
        *enabled |= self.enable_status == 0;
    }

    fn enabled(&self) -> bool {
        self.can_status == 0 && self.can != 0 && self.enable_status == 0
    }

    fn copy(&mut self, api: &Api, source: &Gpu, target: &Gpu, output: &mut [u32]) {
        let mut dest = 0;
        self.context_status = target.select(api).err().unwrap_or(0);
        if self.context_status != 0 {
            return;
        }
        unsafe {
            self.alloc_status = (api.alloc)(&mut dest, BYTES);
            if self.alloc_status != 0 {
                return;
            }
            self.copy_status =
                (api.peer_copy)(dest, target.context, source.dest, source.context, BYTES);
            if self.copy_status == 0 {
                self.sync_status = (api.sync)();
                if self.sync_status == 0 {
                    self.read_status = (api.download)(output.as_mut_ptr().cast(), dest, BYTES);
                    if self.read_status == 0 {
                        self.copy = Check::compare(output, &source.output);
                    }
                }
            }
            self.free_status = (api.free)(dest);
            self.copy.ok &= self.free_status == 0;
        }
    }
}

#[derive(Default)]
struct RingBuffer {
    sum: DevicePtr,
    previous: DevicePtr,
    next: DevicePtr,
    store: DevicePtr,
}

#[derive(Clone, Copy)]
enum Reduction {
    Copy,
    Direct,
}

fn init_ring(
    api: &Api,
    gpus: &[Gpu],
    buffers: &mut [RingBuffer],
    mode: Reduction,
) -> Result<(), Status> {
    for (gpu, data) in gpus.iter().zip(buffers) {
        gpu.select(api)?;
        unsafe {
            status((api.alloc)(&mut data.sum, BYTES))?;
            status((api.alloc)(&mut data.previous, BYTES))?;
            status((api.alloc)(&mut data.next, BYTES))?;
            if matches!(mode, Reduction::Direct) {
                status((api.alloc)(&mut data.store, BYTES))?;
            }
            status((api.copy)(data.sum, gpu.dest, BYTES))?;
            status((api.copy)(data.previous, gpu.dest, BYTES))?;
            status((api.sync)())?;
        }
    }
    Ok(())
}

fn copy_reduce(api: &Api, gpus: &[Gpu], buffers: &mut [RingBuffer]) -> Result<(), Status> {
    for _ in 1..gpus.len() {
        for (index, gpu) in gpus.iter().enumerate() {
            let peer = (index + 1) % gpus.len();
            unsafe {
                status((api.peer_copy)(
                    buffers[index].next,
                    gpu.context,
                    buffers[peer].previous,
                    gpus[peer].context,
                    BYTES,
                ))?;
            }
        }
        for gpu in gpus {
            gpu.synchronize(api)?;
        }
        for (gpu, data) in gpus.iter().zip(&mut *buffers) {
            gpu.select(api)?;
            launch(
                api,
                gpu.add,
                &mut [
                    argument(&mut data.sum),
                    argument(&mut data.next),
                    argument(&mut (WORDS as u32)),
                ],
            )?;
        }
        for (gpu, data) in gpus.iter().zip(&mut *buffers) {
            let result = gpu.synchronize(api);
            std::mem::swap(&mut data.previous, &mut data.next);
            result?;
        }
    }
    Ok(())
}

fn direct_reduce(api: &Api, gpus: &[Gpu], buffers: &[RingBuffer]) -> Result<(), Status> {
    for step in 0..gpus.len() - 1 {
        for (index, gpu) in gpus.iter().enumerate() {
            let data = &buffers[index];
            let peer = &buffers[(index + 1) % gpus.len()];
            let (mut source, mut target) = if step % 2 == 0 {
                (peer.previous, data.next)
            } else {
                (peer.next, data.previous)
            };
            let mut sum = data.sum;
            gpu.select(api)?;
            launch(
                api,
                gpu.accum,
                &mut [
                    argument(&mut source),
                    argument(&mut sum),
                    argument(&mut target),
                    argument(&mut (WORDS as u32)),
                ],
            )?;
        }
        for gpu in gpus {
            gpu.synchronize(api)?;
        }
    }
    Ok(())
}

fn direct_store(api: &Api, gpus: &[Gpu], buffers: &[RingBuffer]) -> Result<(), Status> {
    for (index, gpu) in gpus.iter().enumerate() {
        let mut sum = buffers[index].sum;
        let mut target = buffers[(index + 1) % gpus.len()].store;
        gpu.select(api)?;
        launch(
            api,
            gpu.store,
            &mut [
                argument(&mut sum),
                argument(&mut target),
                argument(&mut (WORDS as u32)),
            ],
        )?;
    }
    for gpu in gpus {
        gpu.synchronize(api)?;
    }
    Ok(())
}

struct RingResult {
    status: Status,
    ok: bool,
    per_gpu: Vec<Check>,
}

impl RingResult {
    fn new(count: usize) -> Self {
        Self {
            status: -1,
            ok: false,
            per_gpu: (0..count).map(|_| Check::default()).collect(),
        }
    }

    fn verify(
        &mut self,
        state: Result<(), Status>,
        job: &RingJob<'_>,
        buffers: &[RingBuffer],
        source: impl Fn(&RingBuffer) -> DevicePtr,
        output: &mut [u32],
    ) {
        self.status = state.err().unwrap_or(0);
        if self.status != 0 {
            return;
        }
        self.ok = true;
        for ((gpu, data), result) in job.gpus.iter().zip(buffers).zip(&mut self.per_gpu) {
            match gpu.select(job.api).and_then(|()| {
                status(unsafe {
                    (job.api.download)(output.as_mut_ptr().cast(), source(data), BYTES)
                })
            }) {
                Ok(()) => *result = Check::compare(output, job.expected),
                Err(rc) if self.status == 0 => self.status = rc,
                Err(_) => {}
            }
            self.ok &= result.ok;
        }
    }

    fn print(&self, key: &str) {
        print!(
            r#""{key}":{{"rc":{},"ok":{},"digest":"0x{:016x}","per_gpu_digests":["#,
            self.status,
            self.ok,
            self.per_gpu.first().map_or(0, |r| r.digest),
        );
        for (index, result) in self.per_gpu.iter().enumerate() {
            if index != 0 {
                print!(",");
            }
            print!(r#""0x{:016x}""#, result.digest);
        }
        print!(r#"],"per_gpu_mismatches":["#);
        for (index, result) in self.per_gpu.iter().enumerate() {
            if index != 0 {
                print!(",");
            }
            print!("{}", result.mismatches);
        }
        print!("]}}");
    }
}

struct RingJob<'a> {
    api: &'a Api,
    gpus: &'a [Gpu],
    expected: &'a [u32],
}

impl RingJob<'_> {
    fn run(
        &self,
        mode: Reduction,
        output: &mut [u32],
        reduce: &mut RingResult,
        store: &mut RingResult,
        teardown: &mut Teardown,
    ) {
        let mut buffers: Vec<_> = self.gpus.iter().map(|_| RingBuffer::default()).collect();
        let state = init_ring(self.api, self.gpus, &mut buffers, mode).and_then(|_| match mode {
            Reduction::Copy => copy_reduce(self.api, self.gpus, &mut buffers),
            Reduction::Direct => direct_reduce(self.api, self.gpus, &buffers),
        });

        reduce.verify(state, self, &buffers, |data| data.sum, output);
        if matches!(mode, Reduction::Direct) && state.is_ok() {
            store.verify(
                direct_store(self.api, self.gpus, &buffers),
                self,
                &buffers,
                |data| data.store,
                output,
            );
        }

        for (gpu, data) in self.gpus.iter().zip(buffers) {
            let allocations = [data.sum, data.previous, data.next, data.store];
            if allocations.iter().any(|&a| a != 0) && teardown.select(self.api, gpu) {
                teardown.free(self.api, &allocations);
            }
        }
    }
}

fn execute(api: &Api) -> bool {
    let mut reported_count = 0;
    let rc_init = unsafe { (api.init)(0) };
    let rc_count = if rc_init == 0 {
        unsafe { (api.count)(&mut reported_count) }
    } else {
        rc_init
    };
    let count = if rc_count == 0 && (2..=MAX_GPUS as i32).contains(&reported_count) {
        reported_count as usize
    } else {
        0
    };
    let mut gpus: Vec<_> = (0..count).map(Gpu::new).collect();
    let mut enum_ok = count >= 2;
    for (index, gpu) in gpus.iter_mut().enumerate() {
        enum_ok &= gpu.enumerate(api, index);
    }
    let uuids_distinct = count >= 2
        && gpus
            .iter()
            .enumerate()
            .all(|(i, gpu)| gpus[..i].iter().all(|other| other.uuid != gpu.uuid));

    let mut all_ctx_ok = enum_ok;
    if enum_ok {
        for gpu in &mut gpus {
            gpu.rc_ctx = unsafe { (api.create)(&mut gpu.context, 0, gpu.device) };
            all_ctx_ok &= gpu.rc_ctx == 0;
        }
    }
    let mut all_kernels_ok = all_ctx_ok;
    let mut expected_sum = vec![0; WORDS];
    if all_ctx_ok {
        for (index, gpu) in gpus.iter_mut().enumerate() {
            gpu.rc_launch = gpu.launch_transform(api, index).err().unwrap_or(0);
        }
        for (index, gpu) in gpus.iter_mut().enumerate() {
            if gpu.rc_launch == 0 {
                gpu.rc_launch = gpu
                    .verify_transform(api, index, &mut expected_sum)
                    .err()
                    .unwrap_or(0);
            }
            all_kernels_ok &= gpu.result.ok;
        }
    }

    let mut links: Vec<_> = (0..count).map(|_| Link::default()).collect();
    let mut all_enabled = false;
    let mut copies_ok = false;
    let mut memcpy = RingResult::new(count);
    let mut direct = RingResult::new(count);
    let mut store = RingResult::new(count);
    let mut teardown = Teardown::default();
    if all_kernels_ok {
        let mut enabled = [[false; MAX_GPUS]; MAX_GPUS];
        let mut scratch = vec![0; WORDS];
        for index in 0..links.len() {
            if count == 2 && index == 1 {
                links[1].forward = links[0].backward;
                links[1].backward = links[0].forward;
                break;
            }
            let link = &mut links[index];
            let next = (index + 1) % count;
            let (source, target) = (&gpus[index], &gpus[next]);
            link.forward.query(api, source, target);
            link.backward.query(api, target, source);
            link.forward
                .enable(api, source, target, &mut enabled[index][next]);
            link.backward
                .enable(api, target, source, &mut enabled[next][index]);
        }
        all_enabled = links
            .iter()
            .all(|link| link.forward.enabled() && link.backward.enabled());
        for (index, link) in links.iter_mut().enumerate() {
            let next = (index + 1) % count;
            link.forward
                .copy(api, &gpus[index], &gpus[next], &mut scratch);
            link.backward
                .copy(api, &gpus[next], &gpus[index], &mut scratch);
        }
        copies_ok = links
            .iter()
            .all(|link| link.forward.copy.ok && link.backward.copy.ok);
        let job = RingJob {
            api,
            gpus: &gpus,
            expected: &expected_sum,
        };
        job.run(
            Reduction::Copy,
            &mut scratch,
            &mut memcpy,
            &mut store,
            &mut teardown,
        );
        if all_enabled {
            job.run(
                Reduction::Direct,
                &mut scratch,
                &mut direct,
                &mut store,
                &mut teardown,
            );
        }

        for (i, gpu) in gpus.iter().enumerate() {
            for (j, peer) in gpus.iter().enumerate() {
                if enabled[i][j] && teardown.select(api, gpu) {
                    teardown.record(unsafe { (api.disable)(peer.context) });
                }
            }
        }
    }
    for gpu in &gpus {
        gpu.close(api, &mut teardown);
    }

    let rc_teardown = teardown.0;
    let passed = rc_teardown == 0
        && enum_ok
        && uuids_distinct
        && all_kernels_ok
        && all_enabled
        && copies_ok
        && memcpy.ok
        && direct.ok
        && store.ok;
    print!(
        r#"{{"passed":{passed},"rc_init":{rc_init},"rc_count":{rc_count},"rc_teardown":{rc_teardown},"device_count":{reported_count},"uuids_distinct":{uuids_distinct},"gpus":["#
    );
    for (index, gpu) in gpus.iter().enumerate() {
        if index != 0 {
            print!(",");
        }
        print!(
            concat!(
                r#"{{"index":{},"name":"{}","uuid":"{}","bdf":"{}","total_mem":{},"#,
                r#""rc_ctx":{},"rc_launch":{},"kernel_ok":{},"mismatches":{},"digest":"0x{:016x}"}}"#,
            ),
            index,
            c_text(&gpu.name),
            uuid_string(&gpu.uuid),
            c_text(&gpu.bdf),
            gpu.memory,
            gpu.rc_ctx,
            gpu.rc_launch,
            gpu.result.ok,
            gpu.result.mismatches,
            gpu.result.digest,
        );
    }
    print!(
        r#"],"p2p":{{"all_peer_enabled":{all_enabled},"all_ring_memcpy_ok":{copies_ok},"ring_links":["#
    );
    for (index, link) in links.iter().enumerate() {
        if index != 0 {
            print!(",");
        }
        let next = (index + 1) % count;
        let (f, b) = (&link.forward, &link.backward);
        print!(
            concat!(
                r#"{{"src":{},"dst":{},"rc_can_fwd":{},"can_fwd":{},"rc_en_ctx_fwd":{},"rc_en_fwd":{},"#,
                r#""rc_can_bwd":{},"can_bwd":{},"rc_en_ctx_bwd":{},"rc_en_bwd":{},"#,
                r#""rc_ctx_fwd":{},"rc_alloc_fwd":{},"rc_memcpy_fwd":{},"rc_sync_fwd":{},"#,
                r#""rc_dtoh_fwd":{},"rc_free_fwd":{},"ok_fwd":{},"digest_fwd":"0x{:016x}","#,
                r#""rc_ctx_bwd":{},"rc_alloc_bwd":{},"rc_memcpy_bwd":{},"rc_sync_bwd":{},"#,
                r#""rc_dtoh_bwd":{},"rc_free_bwd":{},"ok_bwd":{},"digest_bwd":"0x{:016x}"}}"#,
            ),
            index,
            next,
            f.can_status,
            f.can,
            f.enable_context_status,
            f.enable_status,
            b.can_status,
            b.can,
            b.enable_context_status,
            b.enable_status,
            f.context_status,
            f.alloc_status,
            f.copy_status,
            f.sync_status,
            f.read_status,
            f.free_status,
            f.copy.ok,
            f.copy.digest,
            b.context_status,
            b.alloc_status,
            b.copy_status,
            b.sync_status,
            b.read_status,
            b.free_status,
            b.copy.ok,
            b.copy.digest,
        );
    }
    print!(
        r#"],"expected_allreduce_digest":"0x{:016x}","#,
        digest(&expected_sum)
    );
    memcpy.print("memcpy_allreduce");
    print!(",");
    direct.print("direct_p2p_allreduce");
    print!(",");
    store.print("direct_p2p_store");
    println!("}}}}");
    passed
}

fn main() -> ExitCode {
    let library = match open_library(false) {
        Ok(library) => library,
        Err(error) => return report_loader_error(error),
    };
    let result = match Api::load(&library) {
        Ok(api) => ExitCode::from(u8::from(!execute(&api))),
        Err(error) => report_loader_error(error),
    };
    unsafe { library.close() };
    result
}
