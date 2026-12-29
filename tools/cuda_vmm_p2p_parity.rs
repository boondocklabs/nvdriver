// SPDX-License-Identifier: MIT
//! CUDA VMM peer mappings, POSIX-FD aliasing and stream-ordered memory pools.
//! Build: rustc --edition=2024 -O tools/cuda_vmm_p2p_parity.rs -o target/hardware-hello/cuda-vmm-p2p-parity

mod cuda_stress_probe;
mod cuda_uvm_probe;

use cuda_stress_probe::{argument, hash_bytes, open_library, report_loader_error, HASH_OFFSET};
use cuda_uvm_probe::{
    entry_points, Context, Device, DevicePtr, Function, Library, Module, Status, Stream,
};
use std::{
    env,
    ffi::{c_char, c_void, CStr},
    os::fd::{FromRawFd, IntoRawFd, OwnedFd},
    process::ExitCode,
    ptr,
};

unsafe extern "C" {
    fn close(fd: i32) -> i32;
}

fn record(first: &mut Status, rc: Status) -> bool {
    if *first == 0 {
        *first = rc;
    }
    rc == 0
}

type Event = *mut c_void;
type MemoryPool = *mut c_void;

const POSIX_FD_SUPPORTED: i32 = 103;
const MEMORY_POOLS_SUPPORTED: i32 = 115;
const POSIX_FD: i32 = 1;
const READ_WRITE: i32 = 3;
const CHUNK_BYTES: usize = 2 * 1024 * 1024;
const POOL_BYTES: usize = 1024 * 1024;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Location {
    kind: i32,
    device: Device,
}

impl Location {
    fn device(device: Device) -> Self {
        Self { kind: 1, device }
    }
}

#[repr(C)]
pub(crate) struct AllocationProp {
    kind: i32,
    requested_handles: i32,
    location: Location,
    win32_metadata: *mut c_void,
    alloc_flags: [u8; 8],
}

impl AllocationProp {
    fn pinned(device: Device, requested_handles: i32) -> Self {
        Self {
            kind: 1,
            requested_handles,
            location: Location::device(device),
            win32_metadata: ptr::null_mut(),
            alloc_flags: [0; 8],
        }
    }
}

#[repr(C)]
pub(crate) struct Access {
    location: Location,
    flags: i32,
}

impl Access {
    fn read_write(device: Device) -> Self {
        Self {
            location: Location::device(device),
            flags: READ_WRITE,
        }
    }
}

const _: () = {
    assert!(size_of::<Location>() == 8);
    assert!(size_of::<Access>() == 12);
    assert!(std::mem::offset_of!(AllocationProp, alloc_flags) == 24);
    assert!(size_of::<AllocationProp>() == 32);
};

const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry vmm_write_pattern(
    .param .u64 buf_ptr,
    .param .u32 count,
    .param .u32 xor_mask,
    .param .u32 mul_seed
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
    @%p1 bra DONE_W;
    ld.param.u64 %rd1, [buf_ptr];
    ld.param.u32 %r6, [xor_mask];
    ld.param.u32 %r7, [mul_seed];
    mul.lo.u32 %r8, %r4, %r7;
    xor.b32 %r9, %r8, %r6;
    mul.wide.u32 %rd2, %r4, 4;
    add.u64 %rd3, %rd1, %rd2;
    st.global.u32 [%rd3], %r9;
DONE_W:
    ret;
}

.visible .entry vmm_transform_inplace(
    .param .u64 buf_ptr,
    .param .u32 count,
    .param .u32 xor_mask,
    .param .u32 add_base
) {
    .reg .u32 %r<12>;
    .reg .u64 %rd<4>;
    .reg .pred %p<2>;
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %ntid.x;
    mov.u32 %r3, %tid.x;
    mad.lo.u32 %r4, %r1, %r2, %r3;
    ld.param.u32 %r5, [count];
    setp.ge.u32 %p1, %r4, %r5;
    @%p1 bra DONE_T;
    ld.param.u64 %rd1, [buf_ptr];
    ld.param.u32 %r6, [xor_mask];
    ld.param.u32 %r7, [add_base];
    mul.wide.u32 %rd2, %r4, 4;
    add.u64 %rd3, %rd1, %rd2;
    ld.global.u32 %r8, [%rd3];
    xor.b32 %r9, %r8, %r6;
    mul.lo.u32 %r10, %r4, 17;
    add.u32 %r10, %r10, %r7;
    add.u32 %r11, %r9, %r10;
    st.global.u32 [%rd3], %r11;
DONE_T:
    ret;
}
";

entry_points! {
    Api {
        init: fn(u32) = c"cuInit";
        device_get_count: fn(*mut i32) = c"cuDeviceGetCount";
        device_get: fn(*mut Device, i32) = c"cuDeviceGet";
        device_get_attribute: fn(*mut i32, i32, Device) = c"cuDeviceGetAttribute";
        device_get_pci_bus_id: fn(*mut c_char, i32, Device) = c"cuDeviceGetPCIBusId";
        device_can_access_peer: fn(*mut i32, Device, Device) = c"cuDeviceCanAccessPeer";
        ctx_create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        ctx_destroy: fn(Context) = c"cuCtxDestroy_v2";
        ctx_set_current: fn(Context) = c"cuCtxSetCurrent";
        ctx_synchronize: fn() = c"cuCtxSynchronize";
        module_load_data: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        module_get_function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        module_unload: fn(Module) = c"cuModuleUnload";
        launch_kernel: fn(Function, u32, u32, u32, u32, u32, u32, u32, Stream, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
        memcpy_dtoh: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        memcpy_dtoh_async: fn(*mut c_void, DevicePtr, usize, Stream) = c"cuMemcpyDtoHAsync_v2";
        stream_create: fn(*mut Stream, u32) = c"cuStreamCreate";
        stream_destroy: fn(Stream) = c"cuStreamDestroy_v2";
        stream_synchronize: fn(Stream) = c"cuStreamSynchronize";
        stream_wait_event: fn(Stream, Event, u32) = c"cuStreamWaitEvent";
        event_create: fn(*mut Event, u32) = c"cuEventCreate";
        event_destroy: fn(Event) = c"cuEventDestroy_v2";
        event_record: fn(Event, Stream) = c"cuEventRecord";
        mem_get_allocation_granularity: fn(*mut usize, *const AllocationProp, i32) = c"cuMemGetAllocationGranularity";
        mem_address_reserve: fn(*mut DevicePtr, usize, usize, DevicePtr, u64) = c"cuMemAddressReserve";
        mem_address_free: fn(DevicePtr, usize) = c"cuMemAddressFree";
        mem_create: fn(*mut u64, usize, *const AllocationProp, u64) = c"cuMemCreate";
        mem_release: fn(u64) = c"cuMemRelease";
        mem_map: fn(DevicePtr, usize, usize, u64, u64) = c"cuMemMap";
        mem_unmap: fn(DevicePtr, usize) = c"cuMemUnmap";
        mem_set_access: fn(DevicePtr, usize, *const Access, usize) = c"cuMemSetAccess";
        mem_get_access: fn(*mut u64, *const Location, DevicePtr) = c"cuMemGetAccess";
        mem_export_to_shareable_handle: fn(*mut c_void, u64, i32, u64) = c"cuMemExportToShareableHandle";
        mem_import_from_shareable_handle: fn(*mut u64, *mut c_void, i32) = c"cuMemImportFromShareableHandle";
        device_get_default_mem_pool: fn(*mut MemoryPool, Device) = c"cuDeviceGetDefaultMemPool";
        mem_pool_set_access: fn(MemoryPool, *const Access, usize) = c"cuMemPoolSetAccess";
        mem_pool_get_access: fn(*mut i32, MemoryPool, *mut Location) = c"cuMemPoolGetAccess";
        mem_alloc_async: fn(*mut DevicePtr, usize, Stream) = c"cuMemAllocAsync";
        mem_free_async: fn(DevicePtr, Stream) = c"cuMemFreeAsync";
    }
}

macro_rules! statuses {
    ($name:ident { $($field:ident),* $(,)? }) => {
        struct $name {
            $($field: Status,)*
        }
        impl Default for $name {
            fn default() -> Self {
                Self { $($field: -1,)* }
            }
        }
    };
}

statuses!(VmmStatus {
    gran0,
    gran1,
    reserve,
    create0,
    create1,
    map0,
    map1,
    setaccess,
    launch0,
    sync0,
    launch1,
    sync1,
    dtoh,
    unmap,
    rel0,
    rel1,
    freeva,
});
statuses!(IpcStatus {
    create,
    export,
    import,
    map_exp,
    map_imp,
    set_exp,
    set_imp,
    launch0,
    sync0,
    launch1,
    sync1,
    dtoh,
});
statuses!(PoolStatus {
    get,
    setaccess,
    getaccess,
    alloc,
    launch0,
    launch1,
    dtoh,
    free,
    sync0,
    sync1,
});

#[derive(Default)]
struct Gpu {
    device: Device,
    bdf: [c_char; 32],
    attr_fd: i32,
    attr_pool: i32,
    context: Context,
    module: Module,
    write: Function,
    transform: Function,
}

impl Gpu {
    fn open(&mut self, api: &Api) -> bool {
        let ptx = cuda_uvm_probe::device_ptx(PTX, self.device, api.device_get_attribute);
        unsafe {
            (api.ctx_create)(&mut self.context, 0, self.device) == 0
                && (api.module_load_data)(&mut self.module, ptx.as_ptr().cast()) == 0
                && (api.module_get_function)(
                    &mut self.write,
                    self.module,
                    c"vmm_write_pattern".as_ptr(),
                ) == 0
                && (api.module_get_function)(
                    &mut self.transform,
                    self.module,
                    c"vmm_transform_inplace".as_ptr(),
                ) == 0
        }
    }

    fn close(&self, api: &Api, teardown: &mut Status) {
        unsafe {
            if !self.module.is_null() {
                if record(teardown, (api.ctx_set_current)(self.context)) {
                    record(teardown, (api.module_unload)(self.module));
                }
            }
            if !self.context.is_null() {
                record(teardown, (api.ctx_destroy)(self.context));
            }
        }
    }

    fn bdf(&self) -> String {
        let bytes = self
            .bdf
            .iter()
            .take_while(|&&byte| byte != 0)
            .map(|&byte| byte as u8)
            .collect::<Vec<_>>();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

struct Pattern {
    write_xor: u32,
    write_mul: u32,
    transform_xor: u32,
    transform_add: u32,
}

const VMM_PATTERN: Pattern = Pattern {
    write_xor: 0xa5a55a5a,
    write_mul: 2654435761,
    transform_xor: 0x3c3cc3c3,
    transform_add: 0x13579bdf,
};
const IPC_PATTERN: Pattern = Pattern {
    write_xor: 0x55aa33cc,
    write_mul: 2246822519,
    transform_xor: 0xf0f00f0f,
    transform_add: 0x2468ace0,
};
const POOL_PATTERN: Pattern = Pattern {
    write_xor: 0x12345678,
    write_mul: 3266489917,
    transform_xor: 0x9abcdef0,
    transform_add: 0xcafebabe,
};

struct Check {
    passed: bool,
    mismatches: i32,
    digest: u64,
    expected: u64,
}

impl Default for Check {
    fn default() -> Self {
        Self {
            passed: false,
            mismatches: -1,
            digest: 0,
            expected: 0,
        }
    }
}

impl Pattern {
    fn verify(&self, output: &[u32]) -> Check {
        let mut mismatches = 0;
        let mut expected = HASH_OFFSET;
        for (index, &actual) in output.iter().enumerate() {
            let index = index as u32;
            let written = index.wrapping_mul(self.write_mul) ^ self.write_xor;
            let target = (written ^ self.transform_xor)
                .wrapping_add(index.wrapping_mul(17).wrapping_add(self.transform_add));
            mismatches += i32::from(actual != target);
            expected = hash_bytes(expected, target.to_ne_bytes());
        }
        Check {
            passed: mismatches == 0,
            mismatches,
            expected,
            digest: hash_bytes(
                HASH_OFFSET,
                output.iter().flat_map(|word| word.to_ne_bytes()),
            ),
        }
    }
}

fn host_buffer(bytes: usize) -> Option<Vec<u32>> {
    let words = bytes / size_of::<u32>();
    if bytes % size_of::<u32>() != 0 || words > i32::MAX as usize {
        return None;
    }
    let mut output = Vec::new();
    output.try_reserve_exact(words).ok()?;
    output.resize(words, 0);
    Some(output)
}

fn launch(
    api: &Api,
    function: Function,
    stream: Stream,
    mut address: DevicePtr,
    mut count: u32,
    mut mask: u32,
    mut seed: u32,
) -> Status {
    let mut args = [
        argument(&mut address),
        argument(&mut count),
        argument(&mut mask),
        argument(&mut seed),
    ];
    unsafe {
        (api.launch_kernel)(
            function,
            count.div_ceil(256),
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

#[derive(Default)]
struct Transfer {
    launch0: Status,
    sync0: Status,
    launch1: Status,
    sync1: Status,
    dtoh: Status,
    check: Check,
}

struct MappingPair {
    export: DevicePtr,
    import: DevicePtr,
    bytes: usize,
}

fn transfer(api: &Api, gpus: &[Gpu; 2], pair: MappingPair, pattern: &Pattern) -> Transfer {
    let mut result = Transfer {
        launch0: -1,
        sync0: -1,
        launch1: -1,
        sync1: -1,
        dtoh: -1,
        check: Check::default(),
    };
    let Ok(count) = u32::try_from(pair.bytes / size_of::<u32>()) else {
        return result;
    };
    unsafe {
        result.launch0 = (api.ctx_set_current)(gpus[0].context);
        if result.launch0 != 0 {
            return result;
        }
        result.launch0 = launch(
            api,
            gpus[0].write,
            ptr::null_mut(),
            pair.export,
            count,
            pattern.write_xor,
            pattern.write_mul,
        );
        if result.launch0 == 0 {
            result.sync0 = (api.ctx_synchronize)();
        }
        if result.sync0 == 0 {
            result.launch1 = (api.ctx_set_current)(gpus[1].context);
            if result.launch1 != 0 {
                return result;
            }
            result.launch1 = launch(
                api,
                gpus[1].transform,
                ptr::null_mut(),
                pair.import,
                count,
                pattern.transform_xor,
                pattern.transform_add,
            );
            if result.launch1 == 0 {
                result.sync1 = (api.ctx_synchronize)();
            }
        }
        if result.sync1 == 0 {
            if let Some(mut output) = host_buffer(pair.bytes) {
                result.dtoh = (api.ctx_set_current)(gpus[0].context);
                if result.dtoh != 0 {
                    return result;
                }
                result.dtoh =
                    (api.memcpy_dtoh)(output.as_mut_ptr().cast(), pair.export, pair.bytes);
                if result.dtoh == 0 {
                    result.check = pattern.verify(&output);
                }
            }
        }
    }
    result
}

#[derive(Default)]
struct Vmm {
    status: VmmStatus,
    granularity: [usize; 2],
    chunk: usize,
    total: usize,
    access: [u64; 4],
    check: Check,
}

fn check_vmm(api: &Api, gpus: &[Gpu; 2]) -> Vmm {
    let mut report = Vmm::default();
    let r = &mut report.status;
    let [gpu0, gpu1] = gpus;
    let prop0 = AllocationProp::pinned(gpu0.device, 0);
    let prop1 = AllocationProp::pinned(gpu1.device, 0);
    unsafe {
        r.gran0 = (api.mem_get_allocation_granularity)(&mut report.granularity[0], &prop0, 0);
        r.gran1 = (api.mem_get_allocation_granularity)(&mut report.granularity[1], &prop1, 0);
        if r.gran0 != 0 || r.gran1 != 0 || report.granularity.contains(&0) {
            return report;
        }
        let base = match report.granularity.into_iter().max().unwrap_or(0) {
            0 => CHUNK_BYTES,
            granularity => granularity,
        };
        if base > usize::MAX / 4 {
            return report;
        }
        report.chunk = CHUNK_BYTES.div_ceil(base) * base;
        report.total = report.chunk * 2;
        let (chunk, total) = (report.chunk, report.total);
        let (mut va, mut h0, mut h1) = (0, 0, 0);
        r.reserve = (api.mem_address_reserve)(&mut va, total, 0, 0, 0);
        if r.reserve == 0 {
            r.create0 = (api.mem_create)(&mut h0, chunk, &prop0, 0);
            r.create1 = (api.mem_create)(&mut h1, chunk, &prop1, 0);
        }
        let next = va.wrapping_add(chunk as u64);
        if r.create0 == 0 && r.create1 == 0 {
            r.map0 = (api.mem_map)(va, chunk, 0, h0, 0);
            r.map1 = (api.mem_map)(next, chunk, 0, h1, 0);
        }
        if r.map0 == 0 && r.map1 == 0 {
            let access = [
                Access::read_write(gpu0.device),
                Access::read_write(gpu1.device),
            ];
            r.setaccess = (api.mem_set_access)(va, total, access.as_ptr(), access.len());
            let mut found = [0; 4];
            for (slot, (address, device)) in [(va, gpu0), (va, gpu1), (next, gpu0), (next, gpu1)]
                .into_iter()
                .enumerate()
            {
                found[slot] = (api.mem_get_access)(
                    &mut report.access[slot],
                    &Location::device(device.device),
                    address,
                );
            }
            if r.setaccess == 0 {
                let x = transfer(
                    api,
                    gpus,
                    MappingPair {
                        export: va,
                        import: va,
                        bytes: total,
                    },
                    &VMM_PATTERN,
                );
                (r.launch0, r.sync0, r.launch1, r.sync1, r.dtoh) =
                    (x.launch0, x.sync0, x.launch1, x.sync1, x.dtoh);
                report.check = x.check;
                report.check.passed &= found == [0; 4] && report.access == [READ_WRITE as u64; 4];
            }
        }

        r.unmap = match (r.map0, r.map1) {
            (0, 0) => (api.mem_unmap)(va, total),
            (0, _) => (api.mem_unmap)(va, chunk),
            (_, 0) => (api.mem_unmap)(next, chunk),
            _ => -1,
        };
        if r.create0 == 0 {
            r.rel0 = (api.mem_release)(h0);
        }
        if r.create1 == 0 {
            r.rel1 = (api.mem_release)(h1);
        }
        if r.reserve == 0 {
            r.freeva = (api.mem_address_free)(va, total);
        }
        report.check.passed &= [r.unmap, r.rel0, r.rel1, r.freeva] == [0; 4];
    }
    report
}

#[derive(Default)]
struct Ipc {
    teardown: Status,
    status: IpcStatus,
    check: Check,
}

fn check_ipc(api: &Api, gpus: &[Gpu; 2], chunk: usize) -> Ipc {
    let mut report = Ipc::default();
    let r = &mut report.status;
    let prop = AllocationProp::pinned(gpus[0].device, POSIX_FD);
    let (mut export, mut import) = (0, 0);
    let mut fd = -1;
    unsafe {
        r.create = (api.mem_create)(&mut export, chunk, &prop, 0);
        if r.create != 0 {
            return report;
        }
        r.export = (api.mem_export_to_shareable_handle)(argument(&mut fd), export, POSIX_FD, 0);
        let fd_owner = (fd >= 0).then(|| OwnedFd::from_raw_fd(fd));
        if r.export == 0 && fd_owner.is_some() {
            r.import = (api.mem_import_from_shareable_handle)(
                &mut import,
                ptr::without_provenance_mut(fd as usize),
                POSIX_FD,
            );
        }
        if r.import == 0 {
            let (mut export_va, mut import_va) = (0, 0);
            let reserve_export = (api.mem_address_reserve)(&mut export_va, chunk, 0, 0, 0);
            let reserve_import = (api.mem_address_reserve)(&mut import_va, chunk, 0, 0, 0);
            if reserve_export == 0 && reserve_import == 0 {
                r.map_exp = (api.mem_map)(export_va, chunk, 0, export, 0);
                r.map_imp = (api.mem_map)(import_va, chunk, 0, import, 0);
                if r.map_exp == 0 && r.map_imp == 0 {
                    r.set_exp = (api.mem_set_access)(
                        export_va,
                        chunk,
                        &Access::read_write(gpus[0].device),
                        1,
                    );
                    r.set_imp = (api.mem_set_access)(
                        import_va,
                        chunk,
                        &Access::read_write(gpus[1].device),
                        1,
                    );
                }
                if r.set_exp == 0 && r.set_imp == 0 {
                    let x = transfer(
                        api,
                        gpus,
                        MappingPair {
                            export: export_va,
                            import: import_va,
                            bytes: chunk,
                        },
                        &IPC_PATTERN,
                    );
                    (r.launch0, r.sync0, r.launch1, r.sync1, r.dtoh) =
                        (x.launch0, x.sync0, x.launch1, x.sync1, x.dtoh);
                    report.check = x.check;
                }
                if r.map_exp == 0 {
                    record(&mut report.teardown, (api.mem_unmap)(export_va, chunk));
                }
                if r.map_imp == 0 {
                    record(&mut report.teardown, (api.mem_unmap)(import_va, chunk));
                }
            }
            if reserve_export == 0 {
                record(
                    &mut report.teardown,
                    (api.mem_address_free)(export_va, chunk),
                );
            }
            if reserve_import == 0 {
                record(
                    &mut report.teardown,
                    (api.mem_address_free)(import_va, chunk),
                );
            }
            record(&mut report.teardown, (api.mem_release)(import));
        }
        if let Some(owner) = fd_owner {
            if close(owner.into_raw_fd()) != 0 {
                record(
                    &mut report.teardown,
                    -std::io::Error::last_os_error().raw_os_error().unwrap_or(5),
                );
            }
        }
        record(&mut report.teardown, (api.mem_release)(export));
    }
    report.check.passed &= report.teardown == 0;
    report
}

struct Pool {
    teardown: Status,
    status: PoolStatus,
    access: i32,
    check: Check,
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            teardown: 0,
            status: PoolStatus::default(),
            access: -1,
            check: Check::default(),
        }
    }
}

fn check_pool(api: &Api, gpus: &[Gpu; 2], host: &mut Option<Vec<u32>>) -> Pool {
    let mut report = Pool::default();
    let r = &mut report.status;
    let [gpu0, gpu1] = gpus;
    let (mut pool, mut stream0, mut stream1, mut event0, mut event1) = (
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
    );
    const WORDS: u32 = (POOL_BYTES / size_of::<u32>()) as u32;
    unsafe {
        let switch = |gpu: &Gpu| (api.ctx_set_current)(gpu.context);
        let drain = |stream, rc: &mut Status| {
            record(rc, switch(gpu1)) && record(rc, (api.stream_synchronize)(stream))
        };
        r.get = switch(gpu0);
        if r.get == 0 {
            r.get = (api.device_get_default_mem_pool)(&mut pool, gpu0.device);
        }
        if r.get != 0 {
            return report;
        }
        r.setaccess = (api.mem_pool_set_access)(pool, &Access::read_write(gpu1.device), 1);
        r.getaccess =
            (api.mem_pool_get_access)(&mut report.access, pool, &mut Location::device(gpu1.device));
        if r.setaccess != 0 {
            return report;
        }

        let mut address = 0;
        let mut drained = false;
        let mut free_attempted = false;
        if switch(gpu0) == 0
            && (api.stream_create)(&mut stream0, 0) == 0
            && (api.event_create)(&mut event0, 0) == 0
            && switch(gpu1) == 0
            && (api.stream_create)(&mut stream1, 0) == 0
            && (api.event_create)(&mut event1, 0) == 0
        {
            r.alloc = switch(gpu0);
            if r.alloc == 0 {
                r.alloc = (api.mem_alloc_async)(&mut address, POOL_BYTES, stream0);
            }
            if r.alloc == 0 {
                let pattern = POOL_PATTERN;
                r.launch0 = launch(
                    api,
                    gpu0.write,
                    stream0,
                    address,
                    WORDS,
                    pattern.write_xor,
                    pattern.write_mul,
                );
                if r.launch0 == 0
                    && (api.event_record)(event0, stream0) == 0
                    && switch(gpu1) == 0
                    && (api.stream_wait_event)(stream1, event0, 0) == 0
                {
                    r.launch1 = launch(
                        api,
                        gpu1.transform,
                        stream1,
                        address,
                        WORDS,
                        pattern.transform_xor,
                        pattern.transform_add,
                    );
                }
                let launched = r.launch1 == 0;
                let recorded = launched && (api.event_record)(event1, stream1) == 0;
                r.sync1 = 0;
                if launched && !recorded {
                    drained = drain(stream1, &mut r.sync1);
                }

                // Retain the copy destination through context destruction if sync fails.
                *host = host_buffer(POOL_BYTES);
                let mut current = switch(gpu0) == 0;
                let ordered =
                    current && recorded && (api.stream_wait_event)(stream0, event1, 0) == 0;
                if launched && !drained && !ordered {
                    drained = drain(stream1, &mut r.sync1);
                    current = switch(gpu0) == 0;
                }
                if current {
                    if ordered {
                        if let Some(output) = host.as_mut() {
                            r.dtoh = (api.memcpy_dtoh_async)(
                                output.as_mut_ptr().cast(),
                                address,
                                POOL_BYTES,
                                stream0,
                            );
                        }
                    }
                    // Stream 0 may only free the buffer after GPU 1 stops using it.
                    if !launched || drained || ordered {
                        free_attempted = true;
                        r.free = (api.mem_free_async)(address, stream0);
                    }
                    r.sync0 = (api.stream_synchronize)(stream0);
                }
                if !drained {
                    drained = drain(stream1, &mut r.sync1);
                }
                if ordered && [r.getaccess, r.dtoh, r.free, r.sync0, r.sync1] == [0; 5] {
                    if let Some(output) = host.as_ref() {
                        report.check = pattern.verify(output);
                        report.check.passed &= report.access == READ_WRITE;
                    }
                }
            }
        }
        if r.launch1 == 0 && !drained {
            drained = drain(stream1, &mut report.teardown);
        }
        for (gpu, event, stream) in [(gpu0, event0, stream0), (gpu1, event1, stream1)] {
            if event.is_null() && stream.is_null() {
                continue;
            }
            if !record(&mut report.teardown, switch(gpu)) {
                continue;
            }
            if ptr::eq(gpu, gpu0) && r.alloc == 0 && !free_attempted && (r.launch1 != 0 || drained)
            {
                record(&mut report.teardown, (api.mem_free_async)(address, stream0));
                record(&mut report.teardown, (api.stream_synchronize)(stream0));
            }
            if !event.is_null() {
                record(&mut report.teardown, (api.event_destroy)(event));
            }
            if !stream.is_null() {
                record(&mut report.teardown, (api.stream_destroy)(stream));
            }
        }
    }
    report.check.passed &= report.teardown == 0;
    report
}

fn execute(api: &Api) -> bool {
    let rc_init = unsafe { (api.init)(0) };
    let mut device_count = 0;
    let rc_count = if rc_init == 0 {
        unsafe { (api.device_get_count)(&mut device_count) }
    } else {
        rc_init
    };

    let mut gpus = [Gpu::default(), Gpu::default()];
    let mut peer = [0; 2];
    let setup_ok = unsafe {
        let [gpu0, gpu1] = &mut gpus;
        if rc_init == 0
            && rc_count == 0
            && device_count >= 2
            && (api.device_get)(&mut gpu0.device, 0) == 0
            && (api.device_get)(&mut gpu1.device, 1) == 0
        {
            (api.device_get_pci_bus_id)(gpu0.bdf.as_mut_ptr(), gpu0.bdf.len() as i32, gpu0.device)
                == 0
                && (api.device_get_pci_bus_id)(
                    gpu1.bdf.as_mut_ptr(),
                    gpu1.bdf.len() as i32,
                    gpu1.device,
                ) == 0
                && (api.device_can_access_peer)(&mut peer[0], gpu0.device, gpu1.device) == 0
                && (api.device_can_access_peer)(&mut peer[1], gpu1.device, gpu0.device) == 0
                && (api.device_get_attribute)(&mut gpu0.attr_fd, POSIX_FD_SUPPORTED, gpu0.device)
                    == 0
                && (api.device_get_attribute)(&mut gpu1.attr_fd, POSIX_FD_SUPPORTED, gpu1.device)
                    == 0
                && (api.device_get_attribute)(
                    &mut gpu0.attr_pool,
                    MEMORY_POOLS_SUPPORTED,
                    gpu0.device,
                ) == 0
                && (api.device_get_attribute)(
                    &mut gpu1.attr_pool,
                    MEMORY_POOLS_SUPPORTED,
                    gpu1.device,
                ) == 0
                && gpu0.open(api)
                && gpu1.open(api)
        } else {
            false
        }
    };
    let mut pool_buffer = None;
    let (mut vmm, mut ipc, mut pool) = (Vmm::default(), Ipc::default(), Pool::default());
    if setup_ok {
        vmm = check_vmm(api, &gpus);
        if vmm.chunk != 0 {
            ipc = check_ipc(api, &gpus, vmm.chunk);
        }
        pool = check_pool(api, &gpus, &mut pool_buffer);
    }
    let mut teardown = 0;
    for gpu in &gpus {
        gpu.close(api, &mut teardown);
    }
    drop(pool_buffer);

    let passed = setup_ok
        && teardown == 0
        && vmm.check.passed
        && pool.check.passed
        && (gpus[0].attr_fd == 0 || ipc.check.passed);
    println!(
        concat!(
            r#"{{"passed":{},"rc_init":{},"rc_count":{},"rc_teardown":{},"device_count":{},"#,
            r#""bdf0":"{}","bdf1":"{}","can_p2p_01":{},"can_p2p_10":{},"#,
            r#""attr_fd0":{},"attr_fd1":{},"attr_pool0":{},"attr_pool1":{},"#,
            r#""vmm_p2p_ok":{},"vmm_p2p_digest":"0x{:016x}","vmm_p2p_expected_digest":"0x{:016x}","#,
            r#""vmm_p2p_mismatches":{},"vmm_gran0":{},"vmm_gran1":{},"vmm_total_bytes":{},"#,
            r#""vmm_rcs":{{"gran0":{},"gran1":{},"reserve":{},"create0":{},"create1":{},"#,
            r#""map0":{},"map1":{},"setaccess":{},"ga00":{},"ga01":{},"ga10":{},"ga11":{},"#,
            r#""launch0":{},"sync0":{},"launch1":{},"sync1":{},"dtoh":{},"#,
            r#""unmap":{},"rel0":{},"rel1":{},"freeva":{}}},"#,
            r#""vmm_ipc_fd_ok":{},"vmm_ipc_fd_digest":"0x{:016x}","vmm_ipc_fd_expected_digest":"0x{:016x}","#,
            r#""vmm_ipc_fd_mismatches":{},"#,
            r#""vmm_ipc_fd_rcs":{{"create":{},"export":{},"import":{},"map_exp":{},"map_imp":{},"#,
            r#""set_exp":{},"set_imp":{},"launch0":{},"sync0":{},"launch1":{},"sync1":{},"dtoh":{},"teardown":{}}},"#,
            r#""pool_p2p_ok":{},"pool_p2p_digest":"0x{:016x}","pool_p2p_expected_digest":"0x{:016x}","#,
            r#""pool_p2p_mismatches":{},"pool_access_flags":{},"#,
            r#""pool_rcs":{{"get":{},"setaccess":{},"getaccess":{},"alloc":{},"#,
            r#""launch0":{},"launch1":{},"dtoh":{},"free":{},"sync0":{},"sync1":{},"teardown":{}}}}}"#,
        ),
        passed,
        rc_init,
        rc_count,
        teardown,
        device_count,
        gpus[0].bdf(),
        gpus[1].bdf(),
        peer[0],
        peer[1],
        gpus[0].attr_fd,
        gpus[1].attr_fd,
        gpus[0].attr_pool,
        gpus[1].attr_pool,
        vmm.check.passed,
        vmm.check.digest,
        vmm.check.expected,
        vmm.check.mismatches,
        vmm.granularity[0],
        vmm.granularity[1],
        vmm.total,
        vmm.status.gran0,
        vmm.status.gran1,
        vmm.status.reserve,
        vmm.status.create0,
        vmm.status.create1,
        vmm.status.map0,
        vmm.status.map1,
        vmm.status.setaccess,
        vmm.access[0],
        vmm.access[1],
        vmm.access[2],
        vmm.access[3],
        vmm.status.launch0,
        vmm.status.sync0,
        vmm.status.launch1,
        vmm.status.sync1,
        vmm.status.dtoh,
        vmm.status.unmap,
        vmm.status.rel0,
        vmm.status.rel1,
        vmm.status.freeva,
        ipc.check.passed,
        ipc.check.digest,
        ipc.check.expected,
        ipc.check.mismatches,
        ipc.status.create,
        ipc.status.export,
        ipc.status.import,
        ipc.status.map_exp,
        ipc.status.map_imp,
        ipc.status.set_exp,
        ipc.status.set_imp,
        ipc.status.launch0,
        ipc.status.sync0,
        ipc.status.launch1,
        ipc.status.sync1,
        ipc.status.dtoh,
        ipc.teardown,
        pool.check.passed,
        pool.check.digest,
        pool.check.expected,
        pool.check.mismatches,
        pool.access,
        pool.status.get,
        pool.status.setaccess,
        pool.status.getaccess,
        pool.status.alloc,
        pool.status.launch0,
        pool.status.launch1,
        pool.status.dtoh,
        pool.status.free,
        pool.status.sync0,
        pool.status.sync1,
        pool.teardown,
    );
    passed
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("usage: {}", program.to_string_lossy());
        return 2.into();
    }
    let library = match open_library(false) {
        Ok(library) => library,
        Err(error) => return report_loader_error(error),
    };
    let status = match Api::load(&library) {
        Ok(api) => u8::from(!execute(&api)).into(),
        Err(error) => report_loader_error(error),
    };
    unsafe { library.close() };
    status
}
