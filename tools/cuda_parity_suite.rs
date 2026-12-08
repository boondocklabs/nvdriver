//! CUDA Driver API and math library workloads shared by the stock and Rust driver runs.
#![allow(non_camel_case_types, non_snake_case)]
#![allow(unsafe_op_in_unsafe_fn, unused_assignments)]

use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::{mem, process, ptr};

#[repr(C)]
struct File {
    opaque: [u8; 0],
}

const RTLD_NOW: c_int = 2;

unsafe extern "C" {
    static stderr: *mut File;
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
    fn fprintf(stream: *mut File, format: *const c_char, ...) -> c_int;
    fn printf(format: *const c_char, ...) -> c_int;
    fn snprintf(buffer: *mut c_char, len: usize, format: *const c_char, ...) -> c_int;
    fn malloc(bytes: usize) -> *mut c_void;
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn free(pointer: *mut c_void);
    fn posix_memalign(pointer: *mut *mut c_void, alignment: usize, bytes: usize) -> c_int;
    fn memset(pointer: *mut c_void, byte: c_int, size: usize) -> *mut c_void;
    fn memcpy(dst: *mut c_void, src: *const c_void, size: usize) -> *mut c_void;
    fn memcmp(left: *const c_void, right: *const c_void, size: usize) -> c_int;
    fn getenv(key: *const c_char) -> *mut c_char;
    fn strtol(input: *const c_char, end: *mut *mut c_char, radix: c_int) -> c_long;
    fn pipe(fds: *mut c_int) -> c_int;
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn read(fd: c_int, buffer: *mut c_void, bytes: usize) -> isize;
    fn write(fd: c_int, buffer: *const c_void, bytes: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn _exit(status: c_int) -> !;
}

unsafe fn load_optional_symbol<F: Copy>(library: *mut c_void, name: *const c_char) -> Option<F> {
    let symbol = dlsym(library, name);
    if symbol.is_null() {
        None
    } else {
        assert_eq!(mem::size_of::<F>(), mem::size_of_val(&symbol));
        Some(mem::transmute_copy(&symbol))
    }
}

unsafe fn load_symbol<F: Copy>(library: *mut c_void, name: *const c_char) -> F {
    load_optional_symbol(library, name).unwrap_or_else(|| {
        fprintf(stderr, c"missing symbol: %s\n".as_ptr(), name);
        process::exit(2);
    })
}

unsafe fn must_malloc(bytes: usize) -> *mut c_void {
    let pointer = malloc(bytes.max(1));
    if pointer.is_null() {
        fprintf(stderr, c"malloc(%zu) failed\n".as_ptr(), bytes);
        process::exit(2);
    }
    pointer
}

unsafe fn must_calloc(count: usize, size: usize) -> *mut c_void {
    let pointer = calloc(count.max(1), size.max(1));
    if pointer.is_null() {
        fprintf(stderr, c"calloc(%zu, %zu) failed\n".as_ptr(), count, size);
        process::exit(2);
    }
    pointer
}

unsafe extern "C" fn host_func_cb(data: *mut c_void) {
    data.cast::<u32>().write(0x5a5a1234);
}

unsafe fn select_cuda_device(
    library: *mut c_void,
    out: *mut CUdevice,
    selector: *const c_char,
) -> CUresult {
    if CStr::from_ptr(selector).to_bytes().starts_with(b"dev:") {
        let input = selector.add(4);
        let mut end = ptr::null_mut();
        let ordinal = strtol(input, &mut end, 10);
        if end.is_null() || ptr::eq(end, input) || *end != 0 || !(0..=1024).contains(&ordinal) {
            return 1;
        }
        type DeviceGet = unsafe extern "C" fn(*mut CUdevice, c_int) -> CUresult;
        load_optional_symbol::<DeviceGet>(library, c"cuDeviceGet".as_ptr())
            .map_or(1, |get| get(out, ordinal as c_int))
    } else {
        type DeviceGetByBdf = unsafe extern "C" fn(*mut CUdevice, *const c_char) -> CUresult;
        load_optional_symbol::<DeviceGetByBdf>(library, c"cuDeviceGetByPCIBusId".as_ptr())
            .map_or(1, |get| get(out, selector))
    }
}

macro_rules! check {
    ($call:expr, $name:expr) => {{
        let status = $call;
        if status != 0 {
            let name = $name;
            fprintf(stderr, c"FAIL %s: status=%d\n".as_ptr(), name, status);
            printf(
                c"{\"passed\":false,\"failed_call\":\"%s\",\"status\":%d}\n".as_ptr(),
                name,
                status,
            );
            return 1;
        }
    }};
}

fn main() {
    let arguments: Vec<_> = std::env::args_os()
        .map(|arg| CString::new(arg.as_os_str().as_bytes()).expect("argv contains no NUL"))
        .collect();
    // This single-threaded process forks before initializing CUDA. The binding
    // signatures and repr(C) structures match the CUDA Driver API and library ABI.
    let [_, cubin_path, selector, ..] = arguments.as_slice() else {
        let program = arguments
            .first()
            .map_or(c"cuda-parity-suite", CString::as_c_str);
        unsafe {
            fprintf(
                stderr,
                c"usage: %s <cubin> <bdf>\n".as_ptr(),
                program.as_ptr(),
            )
        };
        process::exit(2);
    };
    let status = unsafe { run(cubin_path, selector) };
    process::exit(status);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_MEMCPY2D_LOCAL {
    srcXInBytes: usize,
    srcY: usize,
    srcMemoryType: c_int,
    srcHost: *const c_void,
    srcDevice: CUdeviceptr,
    srcArray: *mut c_void,
    srcPitch: usize,
    dstXInBytes: usize,
    dstY: usize,
    dstMemoryType: c_int,
    dstHost: *mut c_void,
    dstDevice: CUdeviceptr,
    dstArray: *mut c_void,
    dstPitch: usize,
    WidthInBytes: usize,
    Height: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUipcMemHandle_local {
    reserved: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUipcEventHandle_local {
    reserved: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_KERNEL_NODE_PARAMS_LOCAL {
    func: CUfunction,
    gridDimX: c_uint,
    gridDimY: c_uint,
    gridDimZ: c_uint,
    blockDimX: c_uint,
    blockDimY: c_uint,
    blockDimZ: c_uint,
    sharedMemBytes: c_uint,
    kernelParams: *mut *mut c_void,
    extra: *mut *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUmemAllocationProp_local {
    r#type: c_int,
    requestedHandleTypes: c_int,
    location: MemoryLocation,
    win32HandleMetaData: *mut c_void,
    allocFlags: AllocationFlags,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MemoryLocation {
    r#type: c_int,
    id: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AllocationFlags {
    compressionType: u8,
    gpuDirectRDMACapable: u8,
    usage: u16,
    reserved: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUmemAccessDesc_local {
    location: AccessLocation,
    flags: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AccessLocation {
    r#type: c_int,
    id: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_ARRAY_DESCRIPTOR_LOCAL {
    Width: usize,
    Height: usize,
    Format: c_int,
    NumChannels: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_ARRAY3D_DESCRIPTOR_LOCAL {
    Width: usize,
    Height: usize,
    Depth: usize,
    Format: c_int,
    NumChannels: c_uint,
    Flags: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_RESOURCE_DESC_LOCAL {
    resType: c_int,
    res: Resource,
    flags: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy)]
union Resource {
    array: ArrayResource,
    pad: [u8; 128],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ArrayResource {
    hArray: CUarray,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_TEXTURE_DESC_LOCAL {
    addressMode: [c_int; 3],
    filterMode: c_int,
    flags: c_uint,
    maxAnisotropy: c_uint,
    mipmapFilterMode: c_int,
    mipmapLevelBias: f32,
    minMipmapLevelClamp: f32,
    maxMipmapLevelClamp: f32,
    borderColor: [f32; 4],
    reserved: [c_int; 12],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_MEMSET_NODE_PARAMS_LOCAL {
    dst: CUdeviceptr,
    pitch: usize,
    value: c_uint,
    elementSize: c_uint,
    width: usize,
    height: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CUDA_MEMCPY3D_LOCAL {
    srcXInBytes: usize,
    srcY: usize,
    srcZ: usize,
    srcLOD: usize,
    srcMemoryType: c_int,
    srcHost: *const c_void,
    srcDevice: CUdeviceptr,
    srcArray: *mut c_void,
    reserved0: *mut c_void,
    srcPitch: usize,
    srcHeight: usize,
    dstXInBytes: usize,
    dstY: usize,
    dstZ: usize,
    dstLOD: usize,
    dstMemoryType: c_int,
    dstHost: *mut c_void,
    dstDevice: CUdeviceptr,
    dstArray: *mut c_void,
    reserved1: *mut c_void,
    dstPitch: usize,
    dstHeight: usize,
    WidthInBytes: usize,
    Height: usize,
    Depth: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceAttribute {
    k: *const c_char,
    attr: c_int,
}

type CUgraph = *mut c_void;
type CUgraphNode = *mut c_void;
type CUgraphExec = *mut c_void;
type CUmemGenericAllocationHandle_local = u64;
type CUarray = *mut c_void;
type CUtexObject = u64;
type CUsurfObject = u64;
type cublasHandle_t = *mut c_void;
type cufftHandle = c_int;
type curandGenerator_t = *mut c_void;
type cublasLtHandle_t = *mut c_void;
type cublasLtMatmulDesc_t = *mut c_void;
type cublasLtMatrixLayout_t = *mut c_void;
type nvrtcProgram = *mut c_void;
type cusparseHandle_t = *mut c_void;
type cusparseSpMatDescr_t = *mut c_void;
type cusparseDnVecDescr_t = *mut c_void;
type cusolverDnHandle_t = *mut c_void;
type CUresult = c_int;
type CUdevice = c_int;
type CUcontext = *mut c_void;
type CUmodule = *mut c_void;
type CUfunction = *mut c_void;
type CUstream = *mut c_void;
type CUevent = *mut c_void;
type CUdeviceptr = u64;

const PTX_SHMEM_ATOMIC: &CStr = c".version 6.0
.target sm_70
.address_size 64
.visible .entry shmem_atomic_sum(
    .param .u64 out_ptr,
    .param .u32 scale
) {
    .shared .align 4 .u32 sdata[256];
    .reg .u32 %r<12>;
    .reg .u64 %rd<6>;
    .reg .pred %p<4>;
    ld.param.u64 %rd1, [out_ptr];
    ld.param.u32 %r1, [scale];
    mov.u32 %r2, %tid.x;
    mov.u32 %r3, %ctaid.x;
    add.u32 %r4, %r2, %r3;
    add.u32 %r4, %r4, %r1;
    mul.wide.u32 %rd2, %r2, 4;
    mov.u64 %rd3, sdata;
    add.u64 %rd3, %rd3, %rd2;
    st.shared.u32 [%rd3], %r4;
    bar.sync 0;
    setp.ne.u32 %p1, %r2, 0;
    @%p1 bra DONE;
    mov.u32 %r5, 0;
    mov.u32 %r6, 0;
LOOP:
    mul.wide.u32 %rd4, %r6, 4;
    mov.u64 %rd5, sdata;
    add.u64 %rd5, %rd5, %rd4;
    ld.shared.u32 %r7, [%rd5];
    add.u32 %r5, %r5, %r7;
    add.u32 %r6, %r6, 1;
    setp.lt.u32 %p2, %r6, 256;
    @%p2 bra LOOP;
    atom.global.add.u32 %r8, [%rd1], %r5;
    add.u32 %r9, %r3, 1;
    mul.wide.u32 %rd4, %r9, 4;
    add.u64 %rd4, %rd1, %rd4;
    st.global.u32 [%rd4], %r5;
DONE:
    ret;
}
";

const PTX_FP64_3D_DYNSHMEM: &CStr = c".version 6.0
.target sm_70
.address_size 64
.extern .shared .align 8 .b8 dyn_smem[];
.visible .entry fp64_3d_dyn(
    .param .u64 out_ptr
) {
    .reg .u32 %r<16>;
    .reg .u64 %rd<8>;
    .reg .f64 %fd<8>;
    ld.param.u64 %rd1, [out_ptr];
    mov.u32 %r1, %tid.x;
    mov.u32 %r2, %tid.y;
    mov.u32 %r3, %tid.z;
    mov.u32 %r4, %ntid.x;
    mov.u32 %r5, %ntid.y;
    mad.lo.u32 %r6, %r3, %r5, %r2;
    mad.lo.u32 %r6, %r6, %r4, %r1;
    mov.u32 %r7, %ctaid.x;
    mov.u32 %r8, %ctaid.y;
    mov.u32 %r9, %ctaid.z;
    mov.u32 %r10, %nctaid.x;
    mov.u32 %r11, %nctaid.y;
    mad.lo.u32 %r12, %r9, %r11, %r8;
    mad.lo.u32 %r12, %r12, %r10, %r7;
    mul.lo.u32 %r13, %r4, %r5;
    mov.u32 %r14, %ntid.z;
    mul.lo.u32 %r13, %r13, %r14;
    mad.lo.u32 %r15, %r12, %r13, %r6;
    cvt.rn.f64.u32 %fd1, %r15;
    mov.f64 %fd2, 0d3ff6a09e667f3bcd;
    mov.f64 %fd3, 0d3fe0000000000000;
    fma.rn.f64 %fd4, %fd1, %fd2, %fd3;
    mul.wide.u32 %rd2, %r6, 8;
    mov.u64 %rd3, dyn_smem;
    add.u64 %rd3, %rd3, %rd2;
    st.shared.f64 [%rd3], %fd4;
    bar.sync 0;
    ld.shared.f64 %fd5, [%rd3];
    mul.wide.u32 %rd4, %r15, 8;
    add.u64 %rd5, %rd1, %rd4;
    st.global.f64 [%rd5], %fd5;
    ret;
}
";

const PTX_WMMA_SHFL: &CStr = c".version 6.3
.target sm_70
.address_size 64
.visible .entry wmma_shfl_test(
    .param .u64 out_ptr,
    .param .u64 shfl_ptr
) {
    .shared .align 16 .u16 smA[256];
    .shared .align 16 .u16 smB[256];
    .shared .align 16 .f32 smC[256];
    .reg .u16 %h<4>;
    .reg .u32 %r<24>;
    .reg .u64 %rd<12>;
    .reg .f32 %f<16>;
    .reg .b32 %fa<8>;
    .reg .b32 %fb<8>;
    .reg .f32 %fc<8>;
    .reg .pred %p<4>;
    ld.param.u64 %rd1, [out_ptr];
    ld.param.u64 %rd2, [shfl_ptr];
    mov.u32 %r1, %tid.x;
    mov.u16 %h1, 0x3c00;
    mov.u16 %h2, 0x4000;
    mov.u32 %r2, %r1;
FILL:
    setp.ge.u32 %p1, %r2, 256;
    @%p1 bra FILL_DONE;
    mul.wide.u32 %rd3, %r2, 2;
    mov.u64 %rd4, smA;
    add.u64 %rd4, %rd4, %rd3;
    st.shared.u16 [%rd4], %h1;
    mov.u64 %rd5, smB;
    add.u64 %rd5, %rd5, %rd3;
    st.shared.u16 [%rd5], %h2;
    add.u32 %r2, %r2, 32;
    bra FILL;
FILL_DONE:
    bar.sync 0;
    mov.u64 %rd6, smA;
    mov.u64 %rd7, smB;
    mov.u64 %rd8, smC;
    wmma.load.a.sync.aligned.row.m16n16k16.shared.f16 {%fa0,%fa1,%fa2,%fa3,%fa4,%fa5,%fa6,%fa7}, [%rd6], 16;
    wmma.load.b.sync.aligned.col.m16n16k16.shared.f16 {%fb0,%fb1,%fb2,%fb3,%fb4,%fb5,%fb6,%fb7}, [%rd7], 16;
    mov.f32 %fc0, 0f00000000; mov.f32 %fc1, 0f00000000;
    mov.f32 %fc2, 0f00000000; mov.f32 %fc3, 0f00000000;
    mov.f32 %fc4, 0f00000000; mov.f32 %fc5, 0f00000000;
    mov.f32 %fc6, 0f00000000; mov.f32 %fc7, 0f00000000;
    wmma.mma.sync.aligned.row.col.m16n16k16.f32.f32 {%fc0,%fc1,%fc2,%fc3,%fc4,%fc5,%fc6,%fc7}, {%fa0,%fa1,%fa2,%fa3,%fa4,%fa5,%fa6,%fa7}, {%fb0,%fb1,%fb2,%fb3,%fb4,%fb5,%fb6,%fb7}, {%fc0,%fc1,%fc2,%fc3,%fc4,%fc5,%fc6,%fc7};
    wmma.store.d.sync.aligned.row.m16n16k16.shared.f32 [%rd8], {%fc0,%fc1,%fc2,%fc3,%fc4,%fc5,%fc6,%fc7}, 16;
    bar.sync 0;
    mov.u32 %r3, %r1;
COPY:
    setp.ge.u32 %p2, %r3, 256;
    @%p2 bra COPY_DONE;
    mul.wide.u32 %rd9, %r3, 4;
    add.u64 %rd10, %rd8, %rd9;
    ld.shared.f32 %f0, [%rd10];
    add.u64 %rd11, %rd1, %rd9;
    st.global.f32 [%rd11], %f0;
    add.u32 %r3, %r3, 32;
    bra COPY;
COPY_DONE:
    add.u32 %r10, %r1, 1;
    shfl.sync.bfly.b32 %r11, %r10, 16, 31, 0xffffffff; add.u32 %r10, %r10, %r11;
    shfl.sync.bfly.b32 %r11, %r10, 8,  31, 0xffffffff; add.u32 %r10, %r10, %r11;
    shfl.sync.bfly.b32 %r11, %r10, 4,  31, 0xffffffff; add.u32 %r10, %r10, %r11;
    shfl.sync.bfly.b32 %r11, %r10, 2,  31, 0xffffffff; add.u32 %r10, %r10, %r11;
    shfl.sync.bfly.b32 %r11, %r10, 1,  31, 0xffffffff; add.u32 %r10, %r10, %r11;
    mul.wide.u32 %rd9, %r1, 4;
    add.u64 %rd10, %rd2, %rd9;
    st.global.u32 [%rd10], %r10;
    ret;
}
";

const PTX_GLOBAL_AND_TEX: &CStr = c".version 6.0
.target sm_70
.address_size 64
.visible .global .align 4 .u32 g_bias = 0;
.visible .entry add_global_bias(
    .param .u64 out_ptr
) {
    .reg .u32 %r<4>;
    .reg .u64 %rd<4>;
    ld.param.u64 %rd1, [out_ptr];
    mov.u32 %r1, %tid.x;
    ld.global.u32 %r2, [g_bias];
    add.u32 %r3, %r1, %r2;
    mul.wide.u32 %rd2, %r1, 4;
    add.u64 %rd3, %rd1, %rd2;
    st.global.u32 [%rd3], %r3;
    ret;
}
.visible .entry sample_tex2d(
    .param .u64 tex_obj,
    .param .u64 out_ptr
) {
    .reg .u32 %r<6>;
    .reg .u64 %rd<6>;
    .reg .f32 %f<8>;
    ld.param.u64 %rd1, [tex_obj];
    ld.param.u64 %rd2, [out_ptr];
    mov.u32 %r1, %tid.x;
    mov.u32 %r2, %tid.y;
    cvt.rn.f32.u32 %f0, %r1;
    cvt.rn.f32.u32 %f1, %r2;
    add.f32 %f0, %f0, 0f3f000000;
    add.f32 %f1, %f1, 0f3f000000;
    tex.2d.v4.f32.f32 {%f4, %f5, %f6, %f7}, [%rd1, {%f0, %f1}];
    mad.lo.u32 %r3, %r2, 16, %r1;
    mul.wide.u32 %rd3, %r3, 4;
    add.u64 %rd4, %rd2, %rd3;
    st.global.f32 [%rd4], %f4;
    ret;
}
.visible .entry rw_surf3d(
    .param .u64 surf_obj,
    .param .u64 out_ptr
) {
    .reg .u32 %r<10>;
    .reg .u64 %rd<6>;
    ld.param.u64 %rd1, [surf_obj];
    ld.param.u64 %rd2, [out_ptr];
    mov.u32 %r1, %tid.x;
    mov.u32 %r2, %tid.y;
    mov.u32 %r3, %tid.z;
    shl.b32 %r4, %r1, 2;
    mad.lo.u32 %r5, %r3, 64, %r1;
    mad.lo.u32 %r5, %r2, 8, %r5;
    add.u32 %r6, %r5, 100;
    sust.b.3d.b32.trap [%rd1, {%r4, %r2, %r3, %r3}], %r6;
    bar.sync 0;
    suld.b.3d.b32.trap %r7, [%rd1, {%r4, %r2, %r3, %r3}];
    mul.wide.u32 %rd3, %r5, 4;
    add.u64 %rd4, %rd2, %rd3;
    st.global.u32 [%rd4], %r7;
    ret;
}
";

// Start a peer before cuInit. It waits for the parent to send the IPC memory
// and event handles and writes its status back over a separate pipe.
unsafe fn start_ipc_peer(bdf: *const c_char) -> (c_int, c_int, c_int) {
    let mut p2c: [c_int; 2] = [-1, -1];
    let mut c2p: [c_int; 2] = [-1, -1];
    let mut ipc_pid: c_int = -1;
    if pipe(p2c.as_mut_ptr()) == 0 && pipe(c2p.as_mut_ptr()) == 0 {
        ipc_pid = fork();
        if ipc_pid == 0 {
            close(p2c[1]);
            close(c2p[0]);
            let mut hbytes: [u8; 128] = [0; 128];
            let mut status: u8 = 1;
            if read(
                p2c[0],
                ptr::addr_of_mut!(hbytes) as *mut u8 as *mut c_void,
                128,
            ) == 128
            {
                let mut ih: CUipcMemHandle_local = mem::zeroed();
                let mut eh: CUipcEventHandle_local = mem::zeroed();
                memcpy(
                    ptr::addr_of_mut!(ih.reserved) as *mut u8 as *mut c_void,
                    ptr::addr_of_mut!(hbytes) as *mut u8 as *const c_void,
                    64,
                );
                memcpy(
                    ptr::addr_of_mut!(eh.reserved) as *mut u8 as *mut c_void,
                    ((ptr::addr_of_mut!(hbytes) as *mut u8).offset((64) as isize)) as *const c_void,
                    64,
                );
                let clib: *mut c_void = dlopen(c"libcuda.so.1".as_ptr(), RTLD_NOW);
                if !clib.is_null() {
                    let c_init: Option<unsafe extern "C" fn(c_uint) -> CUresult> =
                        load_optional_symbol(clib, c"cuInit".as_ptr());
                    let c_cc: Option<
                        unsafe extern "C" fn(*mut CUcontext, c_uint, CUdevice) -> CUresult,
                    > = load_optional_symbol(clib, c"cuCtxCreate_v2".as_ptr());
                    let c_cd: Option<unsafe extern "C" fn(CUcontext) -> CUresult> =
                        load_optional_symbol(clib, c"cuCtxDestroy_v2".as_ptr());
                    let c_open: Option<
                        unsafe extern "C" fn(
                            *mut CUdeviceptr,
                            CUipcMemHandle_local,
                            c_uint,
                        ) -> CUresult,
                    > = load_optional_symbol(clib, c"cuIpcOpenMemHandle_v2".as_ptr());
                    let c_close: Option<unsafe extern "C" fn(CUdeviceptr) -> CUresult> =
                        load_optional_symbol(clib, c"cuIpcCloseMemHandle".as_ptr());
                    let c_eopen: Option<
                        unsafe extern "C" fn(*mut CUevent, CUipcEventHandle_local) -> CUresult,
                    > = load_optional_symbol(clib, c"cuIpcOpenEventHandle".as_ptr());
                    let c_esync: Option<unsafe extern "C" fn(CUevent) -> CUresult> =
                        load_optional_symbol(clib, c"cuEventSynchronize".as_ptr());
                    let c_edest: Option<unsafe extern "C" fn(CUevent) -> CUresult> =
                        load_optional_symbol(clib, c"cuEventDestroy_v2".as_ptr());
                    let c_dh: Option<
                        unsafe extern "C" fn(*mut c_void, CUdeviceptr, usize) -> CUresult,
                    > = load_optional_symbol(clib, c"cuMemcpyDtoH_v2".as_ptr());
                    let c_ms: Option<unsafe extern "C" fn(CUdeviceptr, c_uint, usize) -> CUresult> =
                        load_optional_symbol(clib, c"cuMemsetD32_v2".as_ptr());
                    let c_sync: Option<unsafe extern "C" fn() -> CUresult> =
                        load_optional_symbol(clib, c"cuCtxSynchronize".as_ptr());
                    let mut d: CUdevice = 0;
                    let mut c: CUcontext = ptr::null_mut();
                    let mut p: CUdeviceptr = 0;
                    let mut ie: CUevent = ptr::null_mut();
                    let mut v: u32 = 0;
                    let r_init: CUresult = if c_init.is_some() {
                        c_init.expect("resolved CUDA entry point")(0)
                    } else {
                        -1
                    };
                    let r_dev: CUresult = if r_init == 0 {
                        select_cuda_device(clib, ptr::addr_of_mut!(d), bdf)
                    } else {
                        -1
                    };
                    let r_cc: CUresult = if (r_dev == 0) && (c_cc.is_some()) {
                        c_cc.expect("resolved CUDA entry point")(ptr::addr_of_mut!(c), 0, d)
                    } else {
                        -1
                    };
                    let mut r_ev: CUresult = if (r_cc == 0) && (c_eopen.is_some()) {
                        c_eopen.expect("resolved CUDA entry point")(ptr::addr_of_mut!(ie), eh)
                    } else {
                        -1
                    };
                    if (r_ev == 0) && (c_esync.is_some()) {
                        r_ev = c_esync.expect("resolved CUDA entry point")(ie);
                    }
                    let r_open: CUresult = if (r_cc == 0) && (c_open.is_some()) {
                        c_open.expect("resolved CUDA entry point")(ptr::addr_of_mut!(p), ih, 1)
                    } else {
                        -1
                    };
                    if r_open == 0 {
                        let r_dh: CUresult = c_dh.expect("resolved CUDA entry point")(
                            ptr::addr_of_mut!(v) as *mut c_void,
                            p,
                            4,
                        );
                        let r_ms: CUresult = if (r_dh == 0) && (v == 1111621632) {
                            c_ms.expect("resolved CUDA entry point")(p, 3203364727, 1024)
                        } else {
                            -1
                        };
                        let r_sy: CUresult = if r_ms == 0 {
                            c_sync.expect("resolved CUDA entry point")()
                        } else {
                            -1
                        };
                        if r_sy == 0 {
                            status = (if r_ev == 0 { 0 } else { 2 }) as u8;
                        }
                        c_close.expect("resolved CUDA entry point")(p);
                        if (!ie.is_null()) && (c_edest.is_some()) {
                            c_edest.expect("resolved CUDA entry point")(ie);
                        }
                        c_cd.expect("resolved CUDA entry point")(c);
                    }
                }
            }
            let _ = write(c2p[1], ptr::from_ref(&status).cast(), 1);
            _exit(status as c_int);
        }
        close(p2c[0]);
        close(c2p[1]);
    }
    (ipc_pid, p2c[1], c2p[0])
}

// The other child completes its own independent CUDA lifecycle before the
// parent loads CUDA.
unsafe fn independent_cuda_process(bdf: *const c_char) -> bool {
    let pid: c_int = fork();
    if pid == 0 {
        let clib: *mut c_void = dlopen(c"libcuda.so.1".as_ptr(), RTLD_NOW);
        if clib.is_null() {
            _exit(10);
        }
        let c_init: Option<unsafe extern "C" fn(c_uint) -> CUresult> =
            load_optional_symbol(clib, c"cuInit".as_ptr());
        let c_cc: Option<unsafe extern "C" fn(*mut CUcontext, c_uint, CUdevice) -> CUresult> =
            load_optional_symbol(clib, c"cuCtxCreate_v2".as_ptr());
        let c_cd: Option<unsafe extern "C" fn(CUcontext) -> CUresult> =
            load_optional_symbol(clib, c"cuCtxDestroy_v2".as_ptr());
        let c_ma: Option<unsafe extern "C" fn(*mut CUdeviceptr, usize) -> CUresult> =
            load_optional_symbol(clib, c"cuMemAlloc_v2".as_ptr());
        let c_mf: Option<unsafe extern "C" fn(CUdeviceptr) -> CUresult> =
            load_optional_symbol(clib, c"cuMemFree_v2".as_ptr());
        let c_ms: Option<unsafe extern "C" fn(CUdeviceptr, c_uint, usize) -> CUresult> =
            load_optional_symbol(clib, c"cuMemsetD32_v2".as_ptr());
        let c_dh: Option<unsafe extern "C" fn(*mut c_void, CUdeviceptr, usize) -> CUresult> =
            load_optional_symbol(clib, c"cuMemcpyDtoH_v2".as_ptr());
        let mut d: CUdevice = 0;
        let mut c: CUcontext = ptr::null_mut();
        let mut p: CUdeviceptr = 0;
        let mut v: u32 = 0;
        if (!(c_init.is_some())) || (c_init.expect("resolved CUDA entry point")(0) != 0) {
            _exit(11);
        }
        if select_cuda_device(clib, ptr::addr_of_mut!(d), bdf) != 0 {
            _exit(12);
        }
        if (!(c_cc.is_some()))
            || (c_cc.expect("resolved CUDA entry point")(ptr::addr_of_mut!(c), 0, d) != 0)
        {
            _exit(13);
        }
        if (!(c_ma.is_some()))
            || (c_ma.expect("resolved CUDA entry point")(ptr::addr_of_mut!(p), 4096) != 0)
        {
            _exit(14);
        }
        if (!(c_ms.is_some()))
            || (c_ms.expect("resolved CUDA entry point")(p, 324508639, 1024) != 0)
        {
            _exit(15);
        }
        if (!(c_dh.is_some()))
            || (c_dh.expect("resolved CUDA entry point")(ptr::addr_of_mut!(v) as *mut c_void, p, 4)
                != 0)
        {
            _exit(16);
        }
        c_mf.expect("resolved CUDA entry point")(p);
        c_cd.expect("resolved CUDA entry point")(c);
        _exit(if v == 324508639 { 0 } else { 17 });
    }
    if pid < 0 {
        return false;
    }
    let mut status = 0;
    // Linux waitpid encodes normal exit with zero in the low seven bits
    // and the child exit code in the high byte.
    waitpid(pid, &mut status, 0) == pid && status & 0xff7f == 0
}


/// Retarget the PTX header for pre-Volta hardware. The instruction body stays byte-identical.
fn ptx_for_device(source: &CStr, major: c_int, minor: c_int) -> CString {
    let mut bytes = source.to_bytes().to_vec();
    if (1..7).contains(&major) && (0..=9).contains(&minor) {
        if let Some(at) = bytes.windows(b".target sm_70\n".len()).position(|w| w == b".target sm_70\n") {
            bytes[at + b".target sm_".len()] = b'0' + major as u8;
            bytes[at + b".target sm_".len() + 1] = b'0' + minor as u8;
        }
    }
    CString::new(bytes).expect("PTX contains no NUL")
}

unsafe fn run(cubin_path: &CStr, bdf: &CStr) -> c_int {
    let cubin_path = cubin_path.as_ptr();
    let bdf = bdf.as_ptr();
    let (ipc_pid, send_to_peer, receive_from_peer) = start_ipc_peer(bdf);
    let mp_ok = independent_cuda_process(bdf) as c_int;
    let lib: *mut c_void = dlopen(c"libcuda.so.1".as_ptr(), RTLD_NOW);
    if lib.is_null() {
        fprintf(
            stderr,
            c"dlopen libcuda.so.1 failed: %s\n".as_ptr(),
            dlerror(),
        );
        return 2;
    }
    let cuInit: unsafe extern "C" fn(c_uint) -> CUresult = load_symbol(lib, c"cuInit".as_ptr());
    let cuDriverGetVersion: unsafe extern "C" fn(*mut c_int) -> CUresult =
        load_symbol(lib, c"cuDriverGetVersion".as_ptr());
    let cuDeviceGetName: unsafe extern "C" fn(*mut c_char, c_int, CUdevice) -> CUresult =
        load_symbol(lib, c"cuDeviceGetName".as_ptr());
    let cuDeviceTotalMem: unsafe extern "C" fn(*mut usize, CUdevice) -> CUresult =
        load_symbol(lib, c"cuDeviceTotalMem_v2".as_ptr());
    let cuDeviceGetAttribute: unsafe extern "C" fn(*mut c_int, c_int, CUdevice) -> CUresult =
        load_symbol(lib, c"cuDeviceGetAttribute".as_ptr());
    let cuDeviceGetUuid: unsafe extern "C" fn(*mut u8, CUdevice) -> CUresult =
        load_symbol(lib, c"cuDeviceGetUuid".as_ptr());
    let cuPointerGetAttribute: unsafe extern "C" fn(*mut c_void, c_int, CUdeviceptr) -> CUresult =
        load_symbol(lib, c"cuPointerGetAttribute".as_ptr());
    let cuEventQuery: unsafe extern "C" fn(CUevent) -> CUresult =
        load_symbol(lib, c"cuEventQuery".as_ptr());
    let cuCtxCreate: unsafe extern "C" fn(*mut CUcontext, c_uint, CUdevice) -> CUresult =
        load_symbol(lib, c"cuCtxCreate_v2".as_ptr());
    let cuCtxDestroy: unsafe extern "C" fn(CUcontext) -> CUresult =
        load_symbol(lib, c"cuCtxDestroy_v2".as_ptr());
    let cuCtxPushCurrent: unsafe extern "C" fn(CUcontext) -> CUresult =
        load_symbol(lib, c"cuCtxPushCurrent_v2".as_ptr());
    let cuCtxPopCurrent: unsafe extern "C" fn(*mut CUcontext) -> CUresult =
        load_symbol(lib, c"cuCtxPopCurrent_v2".as_ptr());
    let cuCtxGetCurrent: unsafe extern "C" fn(*mut CUcontext) -> CUresult =
        load_symbol(lib, c"cuCtxGetCurrent".as_ptr());
    let cuCtxSetCurrent: unsafe extern "C" fn(CUcontext) -> CUresult =
        load_symbol(lib, c"cuCtxSetCurrent".as_ptr());
    let cuModuleLoad: unsafe extern "C" fn(*mut CUmodule, *const c_char) -> CUresult =
        load_symbol(lib, c"cuModuleLoad".as_ptr());
    let cuModuleLoadData: unsafe extern "C" fn(*mut CUmodule, *const c_void) -> CUresult =
        load_symbol(lib, c"cuModuleLoadData".as_ptr());
    let cuModuleUnload: unsafe extern "C" fn(CUmodule) -> CUresult =
        load_symbol(lib, c"cuModuleUnload".as_ptr());
    let cuModuleGetFunction: unsafe extern "C" fn(
        *mut CUfunction,
        CUmodule,
        *const c_char,
    ) -> CUresult = load_symbol(lib, c"cuModuleGetFunction".as_ptr());
    let cuMemGetInfo: unsafe extern "C" fn(*mut usize, *mut usize) -> CUresult =
        load_symbol(lib, c"cuMemGetInfo_v2".as_ptr());
    let cuMemAlloc: unsafe extern "C" fn(*mut CUdeviceptr, usize) -> CUresult =
        load_symbol(lib, c"cuMemAlloc_v2".as_ptr());
    let cuMemAllocPitch: unsafe extern "C" fn(
        *mut CUdeviceptr,
        *mut usize,
        usize,
        usize,
        c_uint,
    ) -> CUresult = load_symbol(lib, c"cuMemAllocPitch_v2".as_ptr());
    let cuMemFree: unsafe extern "C" fn(CUdeviceptr) -> CUresult =
        load_symbol(lib, c"cuMemFree_v2".as_ptr());
    let cuMemsetD8: unsafe extern "C" fn(CUdeviceptr, u8, usize) -> CUresult =
        load_symbol(lib, c"cuMemsetD8_v2".as_ptr());
    let cuMemsetD16: unsafe extern "C" fn(CUdeviceptr, u16, usize) -> CUresult =
        load_symbol(lib, c"cuMemsetD16_v2".as_ptr());
    let cuMemsetD32: unsafe extern "C" fn(CUdeviceptr, c_uint, usize) -> CUresult =
        load_symbol(lib, c"cuMemsetD32_v2".as_ptr());
    let cuMemsetD32Async: unsafe extern "C" fn(CUdeviceptr, c_uint, usize, CUstream) -> CUresult =
        load_symbol(lib, c"cuMemsetD32Async".as_ptr());
    let cuDevicePrimaryCtxRetain: unsafe extern "C" fn(*mut CUcontext, CUdevice) -> CUresult =
        load_symbol(lib, c"cuDevicePrimaryCtxRetain".as_ptr());
    let cuDevicePrimaryCtxGetState: unsafe extern "C" fn(
        CUdevice,
        *mut c_uint,
        *mut c_int,
    ) -> CUresult = load_symbol(lib, c"cuDevicePrimaryCtxGetState".as_ptr());
    let cuDevicePrimaryCtxRelease: unsafe extern "C" fn(CUdevice) -> CUresult =
        load_symbol(lib, c"cuDevicePrimaryCtxRelease_v2".as_ptr());
    let cuMemcpyHtoD: unsafe extern "C" fn(CUdeviceptr, *const c_void, usize) -> CUresult =
        load_symbol(lib, c"cuMemcpyHtoD_v2".as_ptr());
    let cuMemcpyDtoH: unsafe extern "C" fn(*mut c_void, CUdeviceptr, usize) -> CUresult =
        load_symbol(lib, c"cuMemcpyDtoH_v2".as_ptr());
    let cuMemcpyDtoD: unsafe extern "C" fn(CUdeviceptr, CUdeviceptr, usize) -> CUresult =
        load_symbol(lib, c"cuMemcpyDtoD_v2".as_ptr());
    let cuMemcpy2D: unsafe extern "C" fn(*const CUDA_MEMCPY2D_LOCAL) -> CUresult =
        load_symbol(lib, c"cuMemcpy2D_v2".as_ptr());
    let cuMemcpyHtoDAsync: unsafe extern "C" fn(
        CUdeviceptr,
        *const c_void,
        usize,
        CUstream,
    ) -> CUresult = load_symbol(lib, c"cuMemcpyHtoDAsync_v2".as_ptr());
    let cuMemcpyDtoHAsync: unsafe extern "C" fn(
        *mut c_void,
        CUdeviceptr,
        usize,
        CUstream,
    ) -> CUresult = load_symbol(lib, c"cuMemcpyDtoHAsync_v2".as_ptr());
    let cuMemAllocHost: unsafe extern "C" fn(*mut *mut c_void, usize) -> CUresult =
        load_symbol(lib, c"cuMemAllocHost_v2".as_ptr());
    let cuMemHostAlloc: unsafe extern "C" fn(*mut *mut c_void, usize, c_uint) -> CUresult =
        load_symbol(lib, c"cuMemHostAlloc".as_ptr());
    let cuMemHostGetDevicePointer: unsafe extern "C" fn(
        *mut CUdeviceptr,
        *mut c_void,
        c_uint,
    ) -> CUresult = load_symbol(lib, c"cuMemHostGetDevicePointer_v2".as_ptr());
    let cuMemFreeHost: unsafe extern "C" fn(*mut c_void) -> CUresult =
        load_symbol(lib, c"cuMemFreeHost".as_ptr());
    let cuStreamCreate: unsafe extern "C" fn(*mut CUstream, c_uint) -> CUresult =
        load_symbol(lib, c"cuStreamCreate".as_ptr());
    let cuStreamSynchronize: unsafe extern "C" fn(CUstream) -> CUresult =
        load_symbol(lib, c"cuStreamSynchronize".as_ptr());
    let cuStreamWaitEvent: unsafe extern "C" fn(CUstream, CUevent, c_uint) -> CUresult =
        load_symbol(lib, c"cuStreamWaitEvent".as_ptr());
    let cuStreamDestroy: unsafe extern "C" fn(CUstream) -> CUresult =
        load_symbol(lib, c"cuStreamDestroy_v2".as_ptr());
    let cuEventCreate: unsafe extern "C" fn(*mut CUevent, c_uint) -> CUresult =
        load_symbol(lib, c"cuEventCreate".as_ptr());
    let cuEventRecord: unsafe extern "C" fn(CUevent, CUstream) -> CUresult =
        load_symbol(lib, c"cuEventRecord".as_ptr());
    let cuEventSynchronize: unsafe extern "C" fn(CUevent) -> CUresult =
        load_symbol(lib, c"cuEventSynchronize".as_ptr());
    let cuEventElapsedTime: unsafe extern "C" fn(*mut f32, CUevent, CUevent) -> CUresult =
        load_symbol(lib, c"cuEventElapsedTime".as_ptr());
    let cuEventDestroy: unsafe extern "C" fn(CUevent) -> CUresult =
        load_symbol(lib, c"cuEventDestroy_v2".as_ptr());
    let cuLaunchKernel: unsafe extern "C" fn(
        CUfunction,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        CUstream,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> CUresult = load_symbol(lib, c"cuLaunchKernel".as_ptr());
    let cuLaunchCooperativeKernel: unsafe extern "C" fn(
        CUfunction,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        CUstream,
        *mut *mut c_void,
    ) -> CUresult = load_symbol(lib, c"cuLaunchCooperativeKernel".as_ptr());
    let cuGraphCreate: unsafe extern "C" fn(*mut CUgraph, c_uint) -> CUresult =
        load_symbol(lib, c"cuGraphCreate".as_ptr());
    let cuGraphAddKernelNode: unsafe extern "C" fn(
        *mut CUgraphNode,
        CUgraph,
        *const CUgraphNode,
        usize,
        *const CUDA_KERNEL_NODE_PARAMS_LOCAL,
    ) -> CUresult = load_symbol(lib, c"cuGraphAddKernelNode".as_ptr());
    let cuGraphInstantiateWithFlags: unsafe extern "C" fn(
        *mut CUgraphExec,
        CUgraph,
        u64,
    ) -> CUresult = load_symbol(lib, c"cuGraphInstantiateWithFlags".as_ptr());
    let cuGraphLaunch: unsafe extern "C" fn(CUgraphExec, CUstream) -> CUresult =
        load_symbol(lib, c"cuGraphLaunch".as_ptr());
    let cuGraphExecDestroy: unsafe extern "C" fn(CUgraphExec) -> CUresult =
        load_symbol(lib, c"cuGraphExecDestroy".as_ptr());
    let cuGraphDestroy: unsafe extern "C" fn(CUgraph) -> CUresult =
        load_symbol(lib, c"cuGraphDestroy".as_ptr());
    let cuStreamBeginCapture: unsafe extern "C" fn(CUstream, c_int) -> CUresult =
        load_symbol(lib, c"cuStreamBeginCapture_v2".as_ptr());
    let cuStreamEndCapture: unsafe extern "C" fn(CUstream, *mut CUgraph) -> CUresult =
        load_symbol(lib, c"cuStreamEndCapture".as_ptr());
    let cuCtxGetStreamPriorityRange: unsafe extern "C" fn(*mut c_int, *mut c_int) -> CUresult =
        load_symbol(lib, c"cuCtxGetStreamPriorityRange".as_ptr());
    let cuStreamCreateWithPriority: unsafe extern "C" fn(*mut CUstream, c_uint, c_int) -> CUresult =
        load_symbol(lib, c"cuStreamCreateWithPriority".as_ptr());
    let cuOccupancyMaxActiveBlocksPerMultiprocessor: unsafe extern "C" fn(
        *mut c_int,
        CUfunction,
        c_int,
        usize,
    ) -> CUresult = load_symbol(lib, c"cuOccupancyMaxActiveBlocksPerMultiprocessor".as_ptr());
    let cuMemGetAllocationGranularity: unsafe extern "C" fn(
        *mut usize,
        *const CUmemAllocationProp_local,
        c_int,
    ) -> CUresult = load_symbol(lib, c"cuMemGetAllocationGranularity".as_ptr());
    let cuMemAddressReserve: unsafe extern "C" fn(
        *mut CUdeviceptr,
        usize,
        usize,
        CUdeviceptr,
        u64,
    ) -> CUresult = load_symbol(lib, c"cuMemAddressReserve".as_ptr());
    let cuMemAddressFree: unsafe extern "C" fn(CUdeviceptr, usize) -> CUresult =
        load_symbol(lib, c"cuMemAddressFree".as_ptr());
    let cuMemCreate: unsafe extern "C" fn(
        *mut CUmemGenericAllocationHandle_local,
        usize,
        *const CUmemAllocationProp_local,
        u64,
    ) -> CUresult = load_symbol(lib, c"cuMemCreate".as_ptr());
    let cuMemRelease: unsafe extern "C" fn(CUmemGenericAllocationHandle_local) -> CUresult =
        load_symbol(lib, c"cuMemRelease".as_ptr());
    let cuMemMap: unsafe extern "C" fn(
        CUdeviceptr,
        usize,
        usize,
        CUmemGenericAllocationHandle_local,
        u64,
    ) -> CUresult = load_symbol(lib, c"cuMemMap".as_ptr());
    let cuMemUnmap: unsafe extern "C" fn(CUdeviceptr, usize) -> CUresult =
        load_symbol(lib, c"cuMemUnmap".as_ptr());
    let cuMemSetAccess: unsafe extern "C" fn(
        CUdeviceptr,
        usize,
        *const CUmemAccessDesc_local,
        usize,
    ) -> CUresult = load_symbol(lib, c"cuMemSetAccess".as_ptr());
    let cuMemAllocAsync: unsafe extern "C" fn(*mut CUdeviceptr, usize, CUstream) -> CUresult =
        load_symbol(lib, c"cuMemAllocAsync".as_ptr());
    let cuMemFreeAsync: unsafe extern "C" fn(CUdeviceptr, CUstream) -> CUresult =
        load_symbol(lib, c"cuMemFreeAsync".as_ptr());
    let cuLaunchHostFunc: unsafe extern "C" fn(
        CUstream,
        Option<unsafe extern "C" fn(*mut c_void)>,
        *mut c_void,
    ) -> CUresult = load_symbol(lib, c"cuLaunchHostFunc".as_ptr());
    let cuMemHostRegister: unsafe extern "C" fn(*mut c_void, usize, c_uint) -> CUresult =
        load_symbol(lib, c"cuMemHostRegister_v2".as_ptr());
    let cuMemHostUnregister: unsafe extern "C" fn(*mut c_void) -> CUresult =
        load_symbol(lib, c"cuMemHostUnregister".as_ptr());
    let cuMemGetAddressRange: unsafe extern "C" fn(
        *mut CUdeviceptr,
        *mut usize,
        CUdeviceptr,
    ) -> CUresult = load_symbol(lib, c"cuMemGetAddressRange_v2".as_ptr());
    let cuCtxGetLimit: unsafe extern "C" fn(*mut usize, c_int) -> CUresult =
        load_symbol(lib, c"cuCtxGetLimit".as_ptr());
    let cuCtxSetLimit: unsafe extern "C" fn(c_int, usize) -> CUresult =
        load_symbol(lib, c"cuCtxSetLimit".as_ptr());
    let cuFuncGetAttribute: unsafe extern "C" fn(*mut c_int, c_int, CUfunction) -> CUresult =
        load_symbol(lib, c"cuFuncGetAttribute".as_ptr());
    let cuMemAllocManaged: unsafe extern "C" fn(*mut CUdeviceptr, usize, c_uint) -> CUresult =
        load_symbol(lib, c"cuMemAllocManaged".as_ptr());
    let cuMemAdvise: unsafe extern "C" fn(CUdeviceptr, usize, c_int, CUdevice) -> CUresult =
        load_symbol(lib, c"cuMemAdvise".as_ptr());
    let cuMemPrefetchAsync: unsafe extern "C" fn(
        CUdeviceptr,
        usize,
        CUdevice,
        CUstream,
    ) -> CUresult = load_symbol(lib, c"cuMemPrefetchAsync".as_ptr());
    let cuModuleGetGlobal: unsafe extern "C" fn(
        *mut CUdeviceptr,
        *mut usize,
        CUmodule,
        *const c_char,
    ) -> CUresult = load_symbol(lib, c"cuModuleGetGlobal_v2".as_ptr());
    let cuArrayCreate: unsafe extern "C" fn(
        *mut CUarray,
        *const CUDA_ARRAY_DESCRIPTOR_LOCAL,
    ) -> CUresult = load_symbol(lib, c"cuArrayCreate_v2".as_ptr());
    let cuArray3DCreate: unsafe extern "C" fn(
        *mut CUarray,
        *const CUDA_ARRAY3D_DESCRIPTOR_LOCAL,
    ) -> CUresult = load_symbol(lib, c"cuArray3DCreate_v2".as_ptr());
    let cuArrayDestroy: unsafe extern "C" fn(CUarray) -> CUresult =
        load_symbol(lib, c"cuArrayDestroy".as_ptr());
    let cuTexObjectCreate: unsafe extern "C" fn(
        *mut CUtexObject,
        *const CUDA_RESOURCE_DESC_LOCAL,
        *const CUDA_TEXTURE_DESC_LOCAL,
        *const c_void,
    ) -> CUresult = load_symbol(lib, c"cuTexObjectCreate".as_ptr());
    let cuTexObjectDestroy: unsafe extern "C" fn(CUtexObject) -> CUresult =
        load_symbol(lib, c"cuTexObjectDestroy".as_ptr());
    let cuSurfObjectCreate: unsafe extern "C" fn(
        *mut CUsurfObject,
        *const CUDA_RESOURCE_DESC_LOCAL,
    ) -> CUresult = load_symbol(lib, c"cuSurfObjectCreate".as_ptr());
    let cuSurfObjectDestroy: unsafe extern "C" fn(CUsurfObject) -> CUresult =
        load_symbol(lib, c"cuSurfObjectDestroy".as_ptr());
    let cuGraphAddMemsetNode: unsafe extern "C" fn(
        *mut CUgraphNode,
        CUgraph,
        *const CUgraphNode,
        usize,
        *const CUDA_MEMSET_NODE_PARAMS_LOCAL,
        CUcontext,
    ) -> CUresult = load_symbol(lib, c"cuGraphAddMemsetNode".as_ptr());
    let cuGraphAddMemcpyNode: unsafe extern "C" fn(
        *mut CUgraphNode,
        CUgraph,
        *const CUgraphNode,
        usize,
        *const CUDA_MEMCPY3D_LOCAL,
        CUcontext,
    ) -> CUresult = load_symbol(lib, c"cuGraphAddMemcpyNode".as_ptr());
    let cuIpcGetMemHandle: unsafe extern "C" fn(*mut u8, CUdeviceptr) -> CUresult =
        load_symbol(lib, c"cuIpcGetMemHandle".as_ptr());
    let cuIpcGetEventHandle: unsafe extern "C" fn(*mut u8, CUevent) -> CUresult =
        load_symbol(lib, c"cuIpcGetEventHandle".as_ptr());
    let cuGraphAddChildGraphNode: unsafe extern "C" fn(
        *mut CUgraphNode,
        CUgraph,
        *const CUgraphNode,
        usize,
        CUgraph,
    ) -> CUresult = load_symbol(lib, c"cuGraphAddChildGraphNode".as_ptr());
    let cuStreamWriteValue32: unsafe extern "C" fn(CUstream, CUdeviceptr, u32, c_uint) -> CUresult =
        load_symbol(lib, c"cuStreamWriteValue32_v2".as_ptr());
    let cuStreamWaitValue32: unsafe extern "C" fn(CUstream, CUdeviceptr, u32, c_uint) -> CUresult =
        load_symbol(lib, c"cuStreamWaitValue32_v2".as_ptr());
    let cuCtxSynchronize: unsafe extern "C" fn() -> CUresult =
        load_symbol(lib, c"cuCtxSynchronize".as_ptr());
    check!(cuInit(0), c"cuInit(0)".as_ptr());
    let mut drv_ver: c_int = 0;
    check!(
        cuDriverGetVersion(ptr::addr_of_mut!(drv_ver)),
        c"cuDriverGetVersion(&drv_ver)".as_ptr()
    );
    let mut dev: CUdevice = 0;
    check!(
        select_cuda_device(lib, ptr::addr_of_mut!(dev), bdf),
        c"select_cuda_device(lib, &dev, bdf)".as_ptr()
    );
    let mut cc_major: c_int = 0;
    let mut cc_minor: c_int = 0;
    check!(cuDeviceGetAttribute(&mut cc_major, 75, dev), c"compute major".as_ptr());
    check!(cuDeviceGetAttribute(&mut cc_minor, 76, dev), c"compute minor".as_ptr());
    let ptx_shmem_atomic = ptx_for_device(PTX_SHMEM_ATOMIC, cc_major, cc_minor);
    let ptx_fp64_3d_dynshmem = ptx_for_device(PTX_FP64_3D_DYNSHMEM, cc_major, cc_minor);
    let ptx_global_and_tex = ptx_for_device(PTX_GLOBAL_AND_TEX, cc_major, cc_minor);
    let wmma_skipped = cc_major < 7;
    let mut is_integrated: c_int = 0;
    let mut concurrent_managed: c_int = 1;
    {
        let _ = cuDeviceGetAttribute(ptr::addr_of_mut!(is_integrated), 18, dev);
    };
    {
        let _ = cuDeviceGetAttribute(ptr::addr_of_mut!(concurrent_managed), 89, dev);
    };
    let mut name: [c_char; 128] = [0; 128];
    check!(
        cuDeviceGetName(
            ptr::addr_of_mut!(name) as *mut c_char,
            (mem::size_of::<[c_char; 128]>()) as c_int,
            dev
        ),
        c"cuDeviceGetName(name, sizeof(name), dev)".as_ptr()
    );
    let mut total_mem: usize = 0;
    check!(
        cuDeviceTotalMem(ptr::addr_of_mut!(total_mem), dev),
        c"cuDeviceTotalMem(&total_mem, dev)".as_ptr()
    );
    // Key CUdevice_attribute values to compare bit-for-bit across both drivers
    let attrs: [DeviceAttribute; 26] = [
        DeviceAttribute {
            k: c"max_threads_per_block".as_ptr(),
            attr: 1,
        },
        DeviceAttribute {
            k: c"max_block_dim_x".as_ptr(),
            attr: 2,
        },
        DeviceAttribute {
            k: c"max_grid_dim_x".as_ptr(),
            attr: 5,
        },
        DeviceAttribute {
            k: c"max_shared_mem_per_block".as_ptr(),
            attr: 8,
        },
        DeviceAttribute {
            k: c"warp_size".as_ptr(),
            attr: 10,
        },
        DeviceAttribute {
            k: c"max_registers_per_block".as_ptr(),
            attr: 12,
        },
        DeviceAttribute {
            k: c"clock_rate".as_ptr(),
            attr: 13,
        },
        DeviceAttribute {
            k: c"multiprocessor_count".as_ptr(),
            attr: 16,
        },
        DeviceAttribute {
            k: c"can_map_host_memory".as_ptr(),
            attr: 19,
        },
        DeviceAttribute {
            k: c"compute_mode".as_ptr(),
            attr: 20,
        },
        DeviceAttribute {
            k: c"concurrent_kernels".as_ptr(),
            attr: 31,
        },
        DeviceAttribute {
            k: c"ecc_enabled".as_ptr(),
            attr: 32,
        },
        DeviceAttribute {
            k: c"memory_clock_rate".as_ptr(),
            attr: 36,
        },
        DeviceAttribute {
            k: c"global_memory_bus_width".as_ptr(),
            attr: 37,
        },
        DeviceAttribute {
            k: c"l2_cache_size".as_ptr(),
            attr: 38,
        },
        DeviceAttribute {
            k: c"max_threads_per_mp".as_ptr(),
            attr: 39,
        },
        DeviceAttribute {
            k: c"async_engine_count".as_ptr(),
            attr: 40,
        },
        DeviceAttribute {
            k: c"unified_addressing".as_ptr(),
            attr: 41,
        },
        DeviceAttribute {
            k: c"compute_cap_major".as_ptr(),
            attr: 75,
        },
        DeviceAttribute {
            k: c"compute_cap_minor".as_ptr(),
            attr: 76,
        },
        DeviceAttribute {
            k: c"max_shared_mem_per_mp".as_ptr(),
            attr: 81,
        },
        DeviceAttribute {
            k: c"max_registers_per_mp".as_ptr(),
            attr: 82,
        },
        DeviceAttribute {
            k: c"managed_memory".as_ptr(),
            attr: 83,
        },
        DeviceAttribute {
            k: c"pageable_memory_access".as_ptr(),
            attr: 88,
        },
        DeviceAttribute {
            k: c"cooperative_launch".as_ptr(),
            attr: 95,
        },
        DeviceAttribute {
            k: c"max_blocks_per_mp".as_ptr(),
            attr: 106,
        },
    ];
    let nattrs: usize = mem::size_of::<[DeviceAttribute; 26]>() / mem::size_of::<DeviceAttribute>();
    let mut attr_vals: [c_int; 32] = [0; 32];
    {
        let mut i: usize = 0;
        while i < nattrs {
            check!(
                cuDeviceGetAttribute(ptr::addr_of_mut!(attr_vals[i]), attrs[i].attr, dev),
                c"cuDeviceGetAttribute(&attr_vals[i], attrs[i].attr, dev)".as_ptr()
            );
            i += 1;
        }
    }
    let coop_skipped = attrs.iter().enumerate()
        .find(|(_, attr)| attr.attr == 95)
        .is_none_or(|(index, _)| attr_vals[index] == 0);
    // Test 1: Context create/destroy cycle #1 + HtoD/DtoH + memset + pinned host + stream/event
    let mut ctx: CUcontext = ptr::null_mut();
    check!(
        cuCtxCreate(ptr::addr_of_mut!(ctx), 0, dev),
        c"cuCtxCreate(&ctx, 0, dev)".as_ptr()
    );
    // 1a: Device alloc + cuMemsetD32 + cuMemcpyDtoH (64 KiB)
    let nwords: usize = 16384;
    let mut d_buf: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_buf), nwords * mem::size_of::<u32>()),
        c"cuMemAlloc(&d_buf, nwords * sizeof(uint32_t))".as_ptr()
    );
    check!(
        cuMemsetD32(d_buf, 2774143540, nwords),
        c"cuMemsetD32(d_buf, 0xA55A1234u, nwords)".as_ptr()
    );
    let h_out: *mut u32 = (must_calloc(nwords, mem::size_of::<u32>())) as *mut u32;
    check!(
        cuMemcpyDtoH(h_out as *mut c_void, d_buf, nwords * mem::size_of::<u32>()),
        c"cuMemcpyDtoH(h_out, d_buf, nwords * sizeof(uint32_t))".as_ptr()
    );
    let mut memset_ok: c_int = 1;
    {
        let mut i: usize = 0;
        while i < nwords {
            if *(h_out).add(i) != 2774143540 {
                memset_ok = 0;
                break;
            }
            i += 1;
        }
    }
    // 1b: Pinned host memory + HtoD + DtoH roundtrip (64 KiB)
    let mut h_pin: *mut c_void = ptr::null_mut();
    check!(
        cuMemAllocHost(ptr::addr_of_mut!(h_pin), nwords * mem::size_of::<u32>()),
        c"cuMemAllocHost(&h_pin, nwords * sizeof(uint32_t))".as_ptr()
    );
    let pin_u32: *mut u32 = h_pin as *mut u32;
    {
        let mut i: usize = 0;
        while i < nwords {
            *(pin_u32).add(i) = (1426063360 ^ i * 2654435761 as usize) as u32;
            i += 1;
        }
    }
    check!(
        cuMemcpyHtoD(
            d_buf,
            h_pin as *const c_void,
            nwords * mem::size_of::<u32>()
        ),
        c"cuMemcpyHtoD(d_buf, h_pin, nwords * sizeof(uint32_t))".as_ptr()
    );
    memset(h_out as *mut c_void, 0, nwords * mem::size_of::<u32>());
    check!(
        cuMemcpyDtoH(h_out as *mut c_void, d_buf, nwords * mem::size_of::<u32>()),
        c"cuMemcpyDtoH(h_out, d_buf, nwords * sizeof(uint32_t))".as_ptr()
    );
    let h2d_d2h_ok: c_int = (memcmp(
        h_out as *const c_void,
        h_pin as *const c_void,
        nwords * mem::size_of::<u32>(),
    ) == 0) as c_int;
    check!(cuMemFreeHost(h_pin), c"cuMemFreeHost(h_pin)".as_ptr());
    free(h_out as *mut c_void);
    // 1c: Stream + Event + Multi-launch (4 seeds) of native_hello.sm70.cubin
    let mut module: CUmodule = ptr::null_mut();
    let mut kernel: CUfunction = ptr::null_mut();
    check!(
        cuModuleLoad(ptr::addr_of_mut!(module), cubin_path),
        c"cuModuleLoad(&mod, cubin_path)".as_ptr()
    );
    check!(
        cuModuleGetFunction(ptr::addr_of_mut!(kernel), module, c"native_hello".as_ptr()),
        c"cuModuleGetFunction(&fn, mod, \"native_hello\")".as_ptr()
    );
    let mut stream: CUstream = ptr::null_mut();
    let mut ev: CUevent = ptr::null_mut();
    check!(
        cuStreamCreate(ptr::addr_of_mut!(stream), 0),
        c"cuStreamCreate(&stream, 0)".as_ptr()
    );
    check!(
        cuEventCreate(ptr::addr_of_mut!(ev), 0),
        c"cuEventCreate(&ev, 0)".as_ptr()
    );
    let seeds: [u32; 4] = [317866785, 305419896, 3735928559, 1];
    let mut digests: [u32; 4] = [0, 0, 0, 0];
    let mut kout: [u32; 64] = [0; 64];
    {
        let mut s: c_int = 0;
        while s < 4 {
            let mut seed: u32 = seeds[(s) as usize];
            let mut count: u32 = 64;
            let mut params: [*mut c_void; 3] = [
                ptr::addr_of_mut!(d_buf) as *mut c_void,
                ptr::addr_of_mut!(seed) as *mut c_void,
                ptr::addr_of_mut!(count) as *mut c_void,
            ];
            check!(
                cuLaunchKernel(
                    kernel,
                    1,
                    1,
                    1,
                    64,
                    1,
                    1,
                    0,
                    stream,
                    ptr::addr_of_mut!(params) as *mut *mut c_void,
                    ptr::null_mut()
                ),
                c"cuLaunchKernel(fn, 1, 1, 1, 64, 1, 1, 0, stream, params, NULL)".as_ptr()
            );
            check!(
                cuEventRecord(ev, stream),
                c"cuEventRecord(ev, stream)".as_ptr()
            );
            check!(cuEventSynchronize(ev), c"cuEventSynchronize(ev)".as_ptr());
            check!(
                cuStreamSynchronize(stream),
                c"cuStreamSynchronize(stream)".as_ptr()
            );
            check!(
                cuMemcpyDtoH(
                    ptr::addr_of_mut!(kout) as *mut u32 as *mut c_void,
                    d_buf,
                    mem::size_of::<[u32; 64]>()
                ),
                c"cuMemcpyDtoH(kout, d_buf, sizeof(kout))".as_ptr()
            );
            let mut h: u32 = 2166136261;
            {
                let mut i: c_int = 0;
                while i < 64 {
                    h ^= kout[(i) as usize];
                    h = h.wrapping_mul(16777619);
                    i += 1;
                }
            }
            digests[(s) as usize] = h;
            s += 1;
        }
    }
    // 1d: Large 16 MiB DtoD Copy Engine roundtrip
    let big_words: usize = ((4 * 1024) * 1024) as usize;
    // 16 MiB
    let mut d_big_a: CUdeviceptr = 0;
    let mut d_big_b: CUdeviceptr = 0;
    check!(
        cuMemAlloc(
            ptr::addr_of_mut!(d_big_a),
            big_words * mem::size_of::<u32>()
        ),
        c"cuMemAlloc(&d_big_a, big_words * sizeof(uint32_t))".as_ptr()
    );
    check!(
        cuMemAlloc(
            ptr::addr_of_mut!(d_big_b),
            big_words * mem::size_of::<u32>()
        ),
        c"cuMemAlloc(&d_big_b, big_words * sizeof(uint32_t))".as_ptr()
    );
    check!(
        cuMemsetD32(d_big_a, 324508639, big_words),
        c"cuMemsetD32(d_big_a, 0x13579BDFu, big_words)".as_ptr()
    );
    check!(
        cuMemcpyDtoD(d_big_b, d_big_a, big_words * mem::size_of::<u32>()),
        c"cuMemcpyDtoD(d_big_b, d_big_a, big_words * sizeof(uint32_t))".as_ptr()
    );
    let mut big_sample: [u32; 4] = [0; 4];
    check!(
        cuMemcpyDtoH(ptr::addr_of_mut!(big_sample[0]) as *mut c_void, d_big_b, 4),
        c"cuMemcpyDtoH(&big_sample[0], d_big_b, 4)".as_ptr()
    );
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(big_sample[1]) as *mut c_void,
            d_big_b + ((big_words / 2) * 4) as u64,
            4
        ),
        c"cuMemcpyDtoH(&big_sample[1], d_big_b + (big_words / 2) * 4, 4)".as_ptr()
    );
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(big_sample[2]) as *mut c_void,
            d_big_b + ((big_words - 1) * 4) as u64,
            4
        ),
        c"cuMemcpyDtoH(&big_sample[2], d_big_b + (big_words - 1) * 4, 4)".as_ptr()
    );
    let d2d_16m_ok: c_int = (((big_sample[0] == 324508639) && (big_sample[1] == 324508639))
        && (big_sample[2] == 324508639)) as c_int;
    check!(cuMemFree(d_big_b), c"cuMemFree(d_big_b)".as_ptr());
    check!(cuMemFree(d_big_a), c"cuMemFree(d_big_a)".as_ptr());
    // 1e: Zero-copy mapped host memory (CU_MEMHOSTALLOC_DEVICEMAP = 0x2) + async stream + cross-stream event
    let mut h_mapped: *mut c_void = ptr::null_mut();
    let mut d_mapped: CUdeviceptr = 0;
    check!(
        cuMemHostAlloc(ptr::addr_of_mut!(h_mapped), 4096, 2),
        c"cuMemHostAlloc(&h_mapped, 4096, 0x2)".as_ptr()
    );
    check!(
        cuMemHostGetDevicePointer(ptr::addr_of_mut!(d_mapped), h_mapped, 0),
        c"cuMemHostGetDevicePointer(&d_mapped, h_mapped, 0)".as_ptr()
    );
    memset(h_mapped, 0, 4096);
    let mut s2: CUstream = ptr::null_mut();
    let mut ev_start: CUevent = ptr::null_mut();
    let mut ev_end: CUevent = ptr::null_mut();
    check!(
        cuStreamCreate(ptr::addr_of_mut!(s2), 0),
        c"cuStreamCreate(&s2, 0)".as_ptr()
    );
    check!(
        cuEventCreate(ptr::addr_of_mut!(ev_start), 0),
        c"cuEventCreate(&ev_start, 0)".as_ptr()
    );
    check!(
        cuEventCreate(ptr::addr_of_mut!(ev_end), 0),
        c"cuEventCreate(&ev_end, 0)".as_ptr()
    );
    check!(
        cuEventRecord(ev_start, stream),
        c"cuEventRecord(ev_start, stream)".as_ptr()
    );
    {
        let mut seed: u32 = 317866785;
        let mut count: u32 = 64;
        let mut params: [*mut c_void; 3] = [
            ptr::addr_of_mut!(d_mapped) as *mut c_void,
            ptr::addr_of_mut!(seed) as *mut c_void,
            ptr::addr_of_mut!(count) as *mut c_void,
        ];
        check!(
            cuLaunchKernel(
                kernel,
                1,
                1,
                1,
                64,
                1,
                1,
                0,
                stream,
                ptr::addr_of_mut!(params) as *mut *mut c_void,
                ptr::null_mut()
            ),
            c"cuLaunchKernel(fn, 1, 1, 1, 64, 1, 1, 0, stream, params, NULL)".as_ptr()
        );
    }
    check!(
        cuEventRecord(ev_end, stream),
        c"cuEventRecord(ev_end, stream)".as_ptr()
    );
    check!(
        cuStreamWaitEvent(s2, ev_end, 0),
        c"cuStreamWaitEvent(s2, ev_end, 0)".as_ptr()
    );
    let mut async_out: [u32; 64] = [0; 64];
    check!(
        cuMemcpyHtoDAsync(
            d_buf,
            h_mapped as *const c_void,
            mem::size_of::<[u32; 64]>(),
            s2
        ),
        c"cuMemcpyHtoDAsync(d_buf, h_mapped, sizeof(async_out), s2)".as_ptr()
    );
    check!(
        cuMemcpyDtoHAsync(
            ptr::addr_of_mut!(async_out) as *mut u32 as *mut c_void,
            d_buf,
            mem::size_of::<[u32; 64]>(),
            s2
        ),
        c"cuMemcpyDtoHAsync(async_out, d_buf, sizeof(async_out), s2)".as_ptr()
    );
    check!(cuStreamSynchronize(s2), c"cuStreamSynchronize(s2)".as_ptr());
    let mut elapsed_ms: f32 = -1.0f32;
    check!(
        cuEventElapsedTime(ptr::addr_of_mut!(elapsed_ms), ev_start, ev_end),
        c"cuEventElapsedTime(&elapsed_ms, ev_start, ev_end)".as_ptr()
    );
    let mut mapped_h: u32 = 2166136261;
    {
        let mut i: c_int = 0;
        while i < 64 {
            mapped_h ^= async_out[(i) as usize];
            mapped_h = mapped_h.wrapping_mul(16777619);
            i += 1;
        }
    }
    let zerocopy_ok: c_int = ((mapped_h == digests[0]) && (elapsed_ms >= 0.0f32)) as c_int;
    check!(cuEventDestroy(ev_end), c"cuEventDestroy(ev_end)".as_ptr());
    check!(
        cuEventDestroy(ev_start),
        c"cuEventDestroy(ev_start)".as_ptr()
    );
    check!(cuStreamDestroy(s2), c"cuStreamDestroy(s2)".as_ptr());
    check!(cuMemFreeHost(h_mapped), c"cuMemFreeHost(h_mapped)".as_ptr());
    // 1f: cuMemGetInfo + 64 MiB alloc + cuMemsetD8/D16 + cuMemcpy2D
    let mut free0: usize = 0;
    let mut total0: usize = 0;
    let mut free1: usize = 0;
    let mut total1: usize = 0;
    check!(
        cuMemGetInfo(ptr::addr_of_mut!(free0), ptr::addr_of_mut!(total0)),
        c"cuMemGetInfo(&free0, &total0)".as_ptr()
    );
    let mut d_64m: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_64m), ((64 * 1024) * 1024) as usize),
        c"cuMemAlloc(&d_64m, 64ULL * 1024 * 1024)".as_ptr()
    );
    check!(
        cuMemGetInfo(ptr::addr_of_mut!(free1), ptr::addr_of_mut!(total1)),
        c"cuMemGetInfo(&free1, &total1)".as_ptr()
    );
    check!(
        cuMemsetD8(d_64m, 90, 4096),
        c"cuMemsetD8(d_64m, 0x5Au, 4096)".as_ptr()
    );
    check!(
        cuMemsetD16(d_64m + 4096, 48879, 2048),
        c"cuMemsetD16(d_64m + 4096, 0xBEEFu, 2048)".as_ptr()
    );
    let mut b8: u8 = 0;
    let mut b16: u16 = 0;
    check!(
        cuMemcpyDtoH(ptr::addr_of_mut!(b8) as *mut c_void, d_64m + 4095, 1),
        c"cuMemcpyDtoH(&b8, d_64m + 4095, 1)".as_ptr()
    );
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(b16) as *mut c_void,
            (d_64m + 4096) + 4094,
            2
        ),
        c"cuMemcpyDtoH(&b16, d_64m + 4096 + 4094, 2)".as_ptr()
    );
    let meminfo_64m_ok: c_int = ((((((total0 == total_mem) && (total1 == total_mem))
        && (free0 > free1))
        && ((free0 - free1) as u64 >= (64 * 1024) * 1024))
        && (b8 as c_uint == 90))
        && (b16 as c_uint == 48879)) as c_int;
    check!(cuMemFree(d_64m), c"cuMemFree(d_64m)".as_ptr());
    // 1g: cuMemcpy2D (pitched 2D HtoD -> DtoD -> DtoH: 16 rows x 64 bytes, pitch 256)
    let mut h2d_src: [u8; 4096] = [0; 4096];
    let mut h2d_dst: [u8; 4096] = [0; 4096];
    memset(
        ptr::addr_of_mut!(h2d_src) as *mut u8 as *mut c_void,
        0,
        mem::size_of::<[u8; 4096]>(),
    );
    memset(
        ptr::addr_of_mut!(h2d_dst) as *mut u8 as *mut c_void,
        0,
        mem::size_of::<[u8; 4096]>(),
    );
    {
        let mut r: c_int = 0;
        while r < 16 {
            {
                let mut c: c_int = 0;
                while c < 64 {
                    h2d_src[(r * 256 + c) as usize] = ((r * 37 + c * 13) + 7 & 255) as u8;
                    c += 1;
                }
            }
            r += 1;
        }
    }
    let mut d2d_a: CUdeviceptr = 0;
    let mut d2d_b: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d2d_a), (16 * 256) as usize),
        c"cuMemAlloc(&d2d_a, 16 * 256)".as_ptr()
    );
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d2d_b), (16 * 256) as usize),
        c"cuMemAlloc(&d2d_b, 16 * 256)".as_ptr()
    );
    let mut cp: CUDA_MEMCPY2D_LOCAL = mem::zeroed();
    memset(
        ptr::addr_of_mut!(cp) as *mut c_void,
        0,
        mem::size_of::<CUDA_MEMCPY2D_LOCAL>(),
    );
    cp.srcMemoryType = 1;
    cp.srcHost = ptr::addr_of_mut!(h2d_src) as *mut u8 as *const c_void;
    cp.srcPitch = 256;
    cp.dstMemoryType = 2;
    cp.dstDevice = d2d_a;
    cp.dstPitch = 256;
    cp.WidthInBytes = 64;
    cp.Height = 16;
    check!(
        cuMemcpy2D(ptr::addr_of_mut!(cp) as *const CUDA_MEMCPY2D_LOCAL),
        c"cuMemcpy2D(&cp)".as_ptr()
    );
    memset(
        ptr::addr_of_mut!(cp) as *mut c_void,
        0,
        mem::size_of::<CUDA_MEMCPY2D_LOCAL>(),
    );
    cp.srcMemoryType = 2;
    cp.srcDevice = d2d_a;
    cp.srcPitch = 256;
    cp.dstMemoryType = 2;
    cp.dstDevice = d2d_b;
    cp.dstPitch = 256;
    cp.WidthInBytes = 64;
    cp.Height = 16;
    check!(
        cuMemcpy2D(ptr::addr_of_mut!(cp) as *const CUDA_MEMCPY2D_LOCAL),
        c"cuMemcpy2D(&cp)".as_ptr()
    );
    memset(
        ptr::addr_of_mut!(cp) as *mut c_void,
        0,
        mem::size_of::<CUDA_MEMCPY2D_LOCAL>(),
    );
    cp.srcMemoryType = 2;
    cp.srcDevice = d2d_b;
    cp.srcPitch = 256;
    cp.dstMemoryType = 1;
    cp.dstHost = ptr::addr_of_mut!(h2d_dst) as *mut u8 as *mut c_void;
    cp.dstPitch = 256;
    cp.WidthInBytes = 64;
    cp.Height = 16;
    check!(
        cuMemcpy2D(ptr::addr_of_mut!(cp) as *const CUDA_MEMCPY2D_LOCAL),
        c"cuMemcpy2D(&cp)".as_ptr()
    );
    let mut memcpy2d_ok: c_int = 1;
    {
        let mut r: c_int = 0;
        while (r < 16) && (memcpy2d_ok != 0) {
            if memcmp(
                ((ptr::addr_of_mut!(h2d_src) as *mut u8).offset((r * 256) as isize))
                    as *const c_void,
                ((ptr::addr_of_mut!(h2d_dst) as *mut u8).offset((r * 256) as isize))
                    as *const c_void,
                64,
            ) != 0
            {
                memcpy2d_ok = 0;
            }
            r += 1;
        }
    }
    check!(cuMemFree(d2d_b), c"cuMemFree(d2d_b)".as_ptr());
    check!(cuMemFree(d2d_a), c"cuMemFree(d2d_a)".as_ptr());
    // 1h: Multi-block SM70 PTX kernel (64 blocks x 256 threads = 16,384 threads, shared mem + atomicAdd)
    let mut ptx_mod: CUmodule = ptr::null_mut();
    let mut ptx_fn: CUfunction = ptr::null_mut();
    check!(
        cuModuleLoadData(
            ptr::addr_of_mut!(ptx_mod),
            ptx_shmem_atomic.as_ptr() as *const c_void
        ),
        c"cuModuleLoadData(&ptx_mod, PTX_SHMEM_ATOMIC)".as_ptr()
    );
    check!(
        cuModuleGetFunction(
            ptr::addr_of_mut!(ptx_fn),
            ptx_mod,
            c"shmem_atomic_sum".as_ptr()
        ),
        c"cuModuleGetFunction(&ptx_fn, ptx_mod, \"shmem_atomic_sum\")".as_ptr()
    );
    let mut d_sum: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_sum), 65 * mem::size_of::<u32>()),
        c"cuMemAlloc(&d_sum, 65 * sizeof(uint32_t))".as_ptr()
    );
    check!(
        cuMemsetD32(d_sum, 0, 65),
        c"cuMemsetD32(d_sum, 0, 65)".as_ptr()
    );
    let mut scale: u32 = 7;
    let mut ptx_params: [*mut c_void; 2] = [
        ptr::addr_of_mut!(d_sum) as *mut c_void,
        ptr::addr_of_mut!(scale) as *mut c_void,
    ];
    check!(
        cuLaunchKernel(
            ptx_fn,
            64,
            1,
            1,
            256,
            1,
            1,
            0,
            stream,
            ptr::addr_of_mut!(ptx_params) as *mut *mut c_void,
            ptr::null_mut()
        ),
        c"cuLaunchKernel(ptx_fn, 64, 1, 1, 256, 1, 1, 0, stream, ptx_params, NULL)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut sum_out: [u32; 65] = [0; 65];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(sum_out) as *mut u32 as *mut c_void,
            d_sum,
            mem::size_of::<[u32; 65]>()
        ),
        c"cuMemcpyDtoH(sum_out, d_sum, sizeof(sum_out))".as_ptr()
    );
    let mut expected_total: u32 = 0;
    let mut shmem_atomic_ok: c_int = 1;
    {
        let mut b: u32 = 0;
        while b < 64 {
            let mut exp_b: u32 = 0;
            {
                let mut t: u32 = 0;
                while t < 256 {
                    exp_b += (t + b) + scale;
                    t += 1;
                }
            }
            expected_total += exp_b;
            if sum_out[(1 + b) as usize] != exp_b {
                shmem_atomic_ok = 0;
            }
            b += 1;
        }
    }
    if sum_out[0] != expected_total {
        shmem_atomic_ok = 0;
    }
    check!(cuMemFree(d_sum), c"cuMemFree(d_sum)".as_ptr());
    check!(cuModuleUnload(ptx_mod), c"cuModuleUnload(ptx_mod)".as_ptr());
    // 1j: FP64 (fma.rn.f64) + 3D grid/block (4x2x2 x 8x8x2 = 2048 threads) + dynamic shared mem
    let mut fp64_mod: CUmodule = ptr::null_mut();
    let mut fp64_fn: CUfunction = ptr::null_mut();
    check!(
        cuModuleLoadData(
            ptr::addr_of_mut!(fp64_mod),
            ptx_fp64_3d_dynshmem.as_ptr() as *const c_void
        ),
        c"cuModuleLoadData(&fp64_mod, PTX_FP64_3D_DYNSHMEM)".as_ptr()
    );
    check!(
        cuModuleGetFunction(
            ptr::addr_of_mut!(fp64_fn),
            fp64_mod,
            c"fp64_3d_dyn".as_ptr()
        ),
        c"cuModuleGetFunction(&fp64_fn, fp64_mod, \"fp64_3d_dyn\")".as_ptr()
    );
    let mut d_fp64: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_fp64), 2048 * mem::size_of::<f64>()),
        c"cuMemAlloc(&d_fp64, 2048 * sizeof(double))".as_ptr()
    );
    let mut fp64_params: [*mut c_void; 1] = [ptr::addr_of_mut!(d_fp64) as *mut c_void];
    check!(cuLaunchKernel(fp64_fn, 4, 2, 2, 8, 8, 2, (128 * mem::size_of::<f64>()) as c_uint, stream, ptr::addr_of_mut!(fp64_params) as *mut *mut c_void, ptr::null_mut()), c"cuLaunchKernel(fp64_fn, 4, 2, 2, 8, 8, 2, 128 * sizeof(double), stream, fp64_params, NULL)".as_ptr());
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut fp64_bits: [u64; 2048] = [0; 2048];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(fp64_bits) as *mut u64 as *mut c_void,
            d_fp64,
            mem::size_of::<[u64; 2048]>()
        ),
        c"cuMemcpyDtoH(fp64_bits, d_fp64, sizeof(fp64_bits))".as_ptr()
    );
    let mut fp64_digest: u64 = 0xcbf29ce484222325_u64;
    {
        let mut i: usize = 0;
        while i < 2048 {
            fp64_digest ^= fp64_bits[i];
            fp64_digest = fp64_digest.wrapping_mul(0x100000001b3_u64);
            i += 1;
        }
    }
    check!(cuMemFree(d_fp64), c"cuMemFree(d_fp64)".as_ptr());
    check!(
        cuModuleUnload(fp64_mod),
        c"cuModuleUnload(fp64_mod)".as_ptr()
    );
    // 1k: cuMemAllocPitch + cuMemsetD32Async
    let mut d_pitch: CUdeviceptr = 0;
    let mut pitch: usize = 0;
    check!(
        cuMemAllocPitch(
            ptr::addr_of_mut!(d_pitch),
            ptr::addr_of_mut!(pitch),
            100,
            16,
            4
        ),
        c"cuMemAllocPitch(&d_pitch, &pitch, 100, 16, 4)".as_ptr()
    );
    check!(
        cuMemsetD32Async(d_pitch, 324508639, (pitch / 4) * 16, stream),
        c"cuMemsetD32Async(d_pitch, 0x13579BDFu, (pitch / 4) * 16, stream)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut pitch_w: u32 = 0;
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(pitch_w) as *mut c_void,
            (d_pitch + (pitch * 15) as u64) + 96,
            mem::size_of::<u32>()
        ),
        c"cuMemcpyDtoH(&pitch_w, d_pitch + pitch * 15 + 96, sizeof(pitch_w))".as_ptr()
    );
    let pitch_async_ok: c_int =
        (((pitch >= 100) && (pitch % 256 == 0)) && (pitch_w == 324508639)) as c_int;
    check!(cuMemFree(d_pitch), c"cuMemFree(d_pitch)".as_ptr());
    // 1l: Multi-stream concurrent execution (3 streams launching SM70 kernels + async D2H)
    let mut ms: [CUstream; 3] = [ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
    let mut d_ms: [CUdeviceptr; 3] = [0, 0, 0];
    let mut h_ms: [*mut u32; 3] = [ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
    let mut ms_seeds: [u32; 3] = [286331153, 572662306, 858993459];
    let mut n64: u32 = 64;
    {
        let mut s: c_int = 0;
        while s < 3 {
            check!(
                cuStreamCreate(ptr::addr_of_mut!(ms[(s) as usize]), 0),
                c"cuStreamCreate(&ms[s], 0)".as_ptr()
            );
            check!(
                cuMemAlloc(
                    ptr::addr_of_mut!(d_ms[(s) as usize]),
                    64 * mem::size_of::<u32>()
                ),
                c"cuMemAlloc(&d_ms[s], 64 * sizeof(uint32_t))".as_ptr()
            );
            check!(
                cuMemAllocHost(
                    ptr::addr_of_mut!(h_ms[(s) as usize]) as *mut *mut c_void,
                    64 * mem::size_of::<u32>()
                ),
                c"cuMemAllocHost((void **)&h_ms[s], 64 * sizeof(uint32_t))".as_ptr()
            );
            let mut p: [*mut c_void; 3] = [
                ptr::addr_of_mut!(d_ms[(s) as usize]) as *mut c_void,
                ptr::addr_of_mut!(n64) as *mut c_void,
                ptr::addr_of_mut!(ms_seeds[(s) as usize]) as *mut c_void,
            ];
            check!(
                cuLaunchKernel(
                    kernel,
                    1,
                    1,
                    1,
                    64,
                    1,
                    1,
                    0,
                    ms[(s) as usize],
                    ptr::addr_of_mut!(p) as *mut *mut c_void,
                    ptr::null_mut()
                ),
                c"cuLaunchKernel(fn, 1, 1, 1, 64, 1, 1, 0, ms[s], p, NULL)".as_ptr()
            );
            check!(
                cuMemcpyDtoHAsync(
                    (h_ms[(s) as usize]) as *mut c_void,
                    d_ms[(s) as usize],
                    64 * mem::size_of::<u32>(),
                    ms[(s) as usize]
                ),
                c"cuMemcpyDtoHAsync(h_ms[s], d_ms[s], 64 * sizeof(uint32_t), ms[s])".as_ptr()
            );
            s += 1;
        }
    }
    let mut multistream_digest: u32 = 2166136261;
    {
        let mut s: c_int = 0;
        while s < 3 {
            check!(
                cuStreamSynchronize(ms[(s) as usize]),
                c"cuStreamSynchronize(ms[s])".as_ptr()
            );
            {
                let mut i: c_int = 0;
                while i < 64 {
                    multistream_digest ^= *(h_ms[(s) as usize]).add((i) as usize);
                    multistream_digest = multistream_digest.wrapping_mul(16777619);
                    i += 1;
                }
            }
            check!(
                cuMemFreeHost((h_ms[(s) as usize]) as *mut c_void),
                c"cuMemFreeHost(h_ms[s])".as_ptr()
            );
            check!(
                cuMemFree(d_ms[(s) as usize]),
                c"cuMemFree(d_ms[s])".as_ptr()
            );
            check!(
                cuStreamDestroy(ms[(s) as usize]),
                c"cuStreamDestroy(ms[s])".as_ptr()
            );
            s += 1;
        }
    }
    // 1m: CUDA Graph (create -> add 2 dependent kernel nodes -> instantiate -> launch 2x)
    let mut d_graph: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_graph), 64 * mem::size_of::<u32>()),
        c"cuMemAlloc(&d_graph, 64 * sizeof(uint32_t))".as_ptr()
    );
    let mut g_seed1: u32 = 1145324612;
    let mut g_seed2: u32 = 1431655765;
    let mut gp1: [*mut c_void; 3] = [
        ptr::addr_of_mut!(d_graph) as *mut c_void,
        ptr::addr_of_mut!(n64) as *mut c_void,
        ptr::addr_of_mut!(g_seed1) as *mut c_void,
    ];
    let mut gp2: [*mut c_void; 3] = [
        ptr::addr_of_mut!(d_graph) as *mut c_void,
        ptr::addr_of_mut!(n64) as *mut c_void,
        ptr::addr_of_mut!(g_seed2) as *mut c_void,
    ];
    let mut kn1: CUDA_KERNEL_NODE_PARAMS_LOCAL = CUDA_KERNEL_NODE_PARAMS_LOCAL {
        func: kernel,
        gridDimX: 1,
        gridDimY: 1,
        gridDimZ: 1,
        blockDimX: 64,
        blockDimY: 1,
        blockDimZ: 1,
        sharedMemBytes: 0,
        kernelParams: ptr::addr_of_mut!(gp1) as *mut *mut c_void,
        extra: ptr::null_mut(),
    };
    let mut kn2: CUDA_KERNEL_NODE_PARAMS_LOCAL = CUDA_KERNEL_NODE_PARAMS_LOCAL {
        func: kernel,
        gridDimX: 1,
        gridDimY: 1,
        gridDimZ: 1,
        blockDimX: 64,
        blockDimY: 1,
        blockDimZ: 1,
        sharedMemBytes: 0,
        kernelParams: ptr::addr_of_mut!(gp2) as *mut *mut c_void,
        extra: ptr::null_mut(),
    };
    let mut graph: CUgraph = ptr::null_mut();
    let mut n1: CUgraphNode = ptr::null_mut();
    let mut n2: CUgraphNode = ptr::null_mut();
    let mut gexec: CUgraphExec = ptr::null_mut();
    check!(
        cuGraphCreate(ptr::addr_of_mut!(graph), 0),
        c"cuGraphCreate(&graph, 0)".as_ptr()
    );
    check!(
        cuGraphAddKernelNode(
            ptr::addr_of_mut!(n1),
            graph,
            ptr::null(),
            0,
            ptr::addr_of_mut!(kn1) as *const CUDA_KERNEL_NODE_PARAMS_LOCAL
        ),
        c"cuGraphAddKernelNode(&n1, graph, NULL, 0, &kn1)".as_ptr()
    );
    check!(
        cuGraphAddKernelNode(
            ptr::addr_of_mut!(n2),
            graph,
            ptr::addr_of_mut!(n1) as *const CUgraphNode,
            1,
            ptr::addr_of_mut!(kn2) as *const CUDA_KERNEL_NODE_PARAMS_LOCAL
        ),
        c"cuGraphAddKernelNode(&n2, graph, &n1, 1, &kn2)".as_ptr()
    );
    check!(
        cuGraphInstantiateWithFlags(ptr::addr_of_mut!(gexec), graph, 0),
        c"cuGraphInstantiateWithFlags(&gexec, graph, 0)".as_ptr()
    );
    check!(
        cuGraphLaunch(gexec, stream),
        c"cuGraphLaunch(gexec, stream)".as_ptr()
    );
    check!(
        cuGraphLaunch(gexec, stream),
        c"cuGraphLaunch(gexec, stream)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut graph_out: [u32; 64] = [0; 64];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(graph_out) as *mut u32 as *mut c_void,
            d_graph,
            mem::size_of::<[u32; 64]>()
        ),
        c"cuMemcpyDtoH(graph_out, d_graph, sizeof(graph_out))".as_ptr()
    );
    let mut graph_digest: u32 = 2166136261;
    {
        let mut i: c_int = 0;
        while i < 64 {
            graph_digest ^= graph_out[(i) as usize];
            graph_digest = graph_digest.wrapping_mul(16777619);
            i += 1;
        }
    }
    check!(
        cuGraphExecDestroy(gexec),
        c"cuGraphExecDestroy(gexec)".as_ptr()
    );
    check!(cuGraphDestroy(graph), c"cuGraphDestroy(graph)".as_ptr());
    check!(cuMemFree(d_graph), c"cuMemFree(d_graph)".as_ptr());
    // 1n: Cooperative launch requires the device capability, not a compute-version guess.
    let mut coop_digest: u32 = 2166136261;
    if !coop_skipped {
    let mut d_coop: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_coop), 64 * mem::size_of::<u32>()),
        c"cuMemAlloc(&d_coop, 64 * sizeof(uint32_t))".as_ptr()
    );
    let mut coop_seed: u32 = 1717986918;
    let mut coop_p: [*mut c_void; 3] = [
        ptr::addr_of_mut!(d_coop) as *mut c_void,
        ptr::addr_of_mut!(n64) as *mut c_void,
        ptr::addr_of_mut!(coop_seed) as *mut c_void,
    ];
    check!(
        cuLaunchCooperativeKernel(
            kernel,
            1,
            1,
            1,
            64,
            1,
            1,
            0,
            stream,
            ptr::addr_of_mut!(coop_p) as *mut *mut c_void
        ),
        c"cuLaunchCooperativeKernel(fn, 1, 1, 1, 64, 1, 1, 0, stream, coop_p)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut coop_out: [u32; 64] = [0; 64];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(coop_out) as *mut u32 as *mut c_void,
            d_coop,
            mem::size_of::<[u32; 64]>()
        ),
        c"cuMemcpyDtoH(coop_out, d_coop, sizeof(coop_out))".as_ptr()
    );

    {
        let mut i: c_int = 0;
        while i < 64 {
            coop_digest ^= coop_out[(i) as usize];
            coop_digest = coop_digest.wrapping_mul(16777619);
            i += 1;
        }
    }
    check!(cuMemFree(d_coop), c"cuMemFree(d_coop)".as_ptr());
    }
    // 1o: Volta SM70 Tensor Core WMMA (16x16x16 FP16->FP32) + Warp Shuffle (shfl.sync.bfly)
    let mut wmma_shfl_ok: c_int = 1;
    if !wmma_skipped {
    let mut wmma_mod: CUmodule = ptr::null_mut();
    let mut wmma_fn: CUfunction = ptr::null_mut();
    check!(
        cuModuleLoadData(
            ptr::addr_of_mut!(wmma_mod),
            PTX_WMMA_SHFL.as_ptr() as *const c_void
        ),
        c"cuModuleLoadData(&wmma_mod, PTX_WMMA_SHFL)".as_ptr()
    );
    check!(
        cuModuleGetFunction(
            ptr::addr_of_mut!(wmma_fn),
            wmma_mod,
            c"wmma_shfl_test".as_ptr()
        ),
        c"cuModuleGetFunction(&wmma_fn, wmma_mod, \"wmma_shfl_test\")".as_ptr()
    );
    let mut d_wmma: CUdeviceptr = 0;
    let mut d_shfl: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_wmma), 256 * mem::size_of::<f32>()),
        c"cuMemAlloc(&d_wmma, 256 * sizeof(float))".as_ptr()
    );
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_shfl), 32 * mem::size_of::<u32>()),
        c"cuMemAlloc(&d_shfl, 32 * sizeof(uint32_t))".as_ptr()
    );
    let mut wmma_p: [*mut c_void; 2] = [
        ptr::addr_of_mut!(d_wmma) as *mut c_void,
        ptr::addr_of_mut!(d_shfl) as *mut c_void,
    ];
    check!(
        cuLaunchKernel(
            wmma_fn,
            1,
            1,
            1,
            32,
            1,
            1,
            0,
            stream,
            ptr::addr_of_mut!(wmma_p) as *mut *mut c_void,
            ptr::null_mut()
        ),
        c"cuLaunchKernel(wmma_fn, 1, 1, 1, 32, 1, 1, 0, stream, wmma_p, NULL)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut wmma_out: [f32; 256] = [
        0 as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    let mut shfl_out: [u32; 32] = [0; 32];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(wmma_out) as *mut f32 as *mut c_void,
            d_wmma,
            mem::size_of::<[f32; 256]>()
        ),
        c"cuMemcpyDtoH(wmma_out, d_wmma, sizeof(wmma_out))".as_ptr()
    );
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(shfl_out) as *mut u32 as *mut c_void,
            d_shfl,
            mem::size_of::<[u32; 32]>()
        ),
        c"cuMemcpyDtoH(shfl_out, d_shfl, sizeof(shfl_out))".as_ptr()
    );

    {
        let mut i: c_int = 0;
        while i < 256 {
            if wmma_out[(i) as usize] != 32.0f32 {
                wmma_shfl_ok = 0;
            }
            i += 1;
        }
    }
    {
        let mut i: c_int = 0;
        while i < 32 {
            if shfl_out[(i) as usize] != 528 {
                wmma_shfl_ok = 0;
            }
            i += 1;
        }
    }
    check!(cuMemFree(d_shfl), c"cuMemFree(d_shfl)".as_ptr());
    check!(cuMemFree(d_wmma), c"cuMemFree(d_wmma)".as_ptr());
    check!(
        cuModuleUnload(wmma_mod),
        c"cuModuleUnload(wmma_mod)".as_ptr()
    );
    }
    // 1p: CUDA Stream Capture -> Graph Instantiate -> Launch
    let mut d_cap: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d_cap), 64 * mem::size_of::<u32>()),
        c"cuMemAlloc(&d_cap, 64 * sizeof(uint32_t))".as_ptr()
    );
    let mut cap_seed: u32 = 2004318071;
    let mut cap_p: [*mut c_void; 3] = [
        ptr::addr_of_mut!(d_cap) as *mut c_void,
        ptr::addr_of_mut!(n64) as *mut c_void,
        ptr::addr_of_mut!(cap_seed) as *mut c_void,
    ];
    let mut cap_s: CUstream = ptr::null_mut();
    let mut cap_g: CUgraph = ptr::null_mut();
    let mut cap_e: CUgraphExec = ptr::null_mut();
    check!(
        cuStreamCreate(ptr::addr_of_mut!(cap_s), 0),
        c"cuStreamCreate(&cap_s, 0)".as_ptr()
    );
    check!(
        cuStreamBeginCapture(cap_s, 0),
        c"cuStreamBeginCapture(cap_s, 0)".as_ptr()
    );
    check!(
        cuLaunchKernel(
            kernel,
            1,
            1,
            1,
            64,
            1,
            1,
            0,
            cap_s,
            ptr::addr_of_mut!(cap_p) as *mut *mut c_void,
            ptr::null_mut()
        ),
        c"cuLaunchKernel(fn, 1, 1, 1, 64, 1, 1, 0, cap_s, cap_p, NULL)".as_ptr()
    );
    check!(
        cuStreamEndCapture(cap_s, ptr::addr_of_mut!(cap_g)),
        c"cuStreamEndCapture(cap_s, &cap_g)".as_ptr()
    );
    check!(
        cuGraphInstantiateWithFlags(ptr::addr_of_mut!(cap_e), cap_g, 0),
        c"cuGraphInstantiateWithFlags(&cap_e, cap_g, 0)".as_ptr()
    );
    check!(
        cuGraphLaunch(cap_e, cap_s),
        c"cuGraphLaunch(cap_e, cap_s)".as_ptr()
    );
    check!(
        cuStreamSynchronize(cap_s),
        c"cuStreamSynchronize(cap_s)".as_ptr()
    );
    let mut cap_out: [u32; 64] = [0; 64];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(cap_out) as *mut u32 as *mut c_void,
            d_cap,
            mem::size_of::<[u32; 64]>()
        ),
        c"cuMemcpyDtoH(cap_out, d_cap, sizeof(cap_out))".as_ptr()
    );
    let mut cap_digest: u32 = 2166136261;
    {
        let mut i: c_int = 0;
        while i < 64 {
            cap_digest ^= cap_out[(i) as usize];
            cap_digest = cap_digest.wrapping_mul(16777619);
            i += 1;
        }
    }
    check!(
        cuGraphExecDestroy(cap_e),
        c"cuGraphExecDestroy(cap_e)".as_ptr()
    );
    check!(cuGraphDestroy(cap_g), c"cuGraphDestroy(cap_g)".as_ptr());
    check!(cuStreamDestroy(cap_s), c"cuStreamDestroy(cap_s)".as_ptr());
    check!(cuMemFree(d_cap), c"cuMemFree(d_cap)".as_ptr());
    // 1q: Stream Priority Range + Occupancy API + CUDA Virtual Memory Management (VMM)
    let mut prio_lo: c_int = 0;
    let mut prio_hi: c_int = 0;
    check!(
        cuCtxGetStreamPriorityRange(ptr::addr_of_mut!(prio_lo), ptr::addr_of_mut!(prio_hi)),
        c"cuCtxGetStreamPriorityRange(&prio_lo, &prio_hi)".as_ptr()
    );
    let mut prio_s: CUstream = ptr::null_mut();
    check!(
        cuStreamCreateWithPriority(ptr::addr_of_mut!(prio_s), 0, prio_hi),
        c"cuStreamCreateWithPriority(&prio_s, 0, prio_hi)".as_ptr()
    );
    check!(cuStreamDestroy(prio_s), c"cuStreamDestroy(prio_s)".as_ptr());
    let mut occ_blocks: c_int = 0;
    check!(
        cuOccupancyMaxActiveBlocksPerMultiprocessor(ptr::addr_of_mut!(occ_blocks), kernel, 64, 0),
        c"cuOccupancyMaxActiveBlocksPerMultiprocessor(&occ_blocks, fn, 64, 0)".as_ptr()
    );
    let mut vmm_prop: CUmemAllocationProp_local = mem::zeroed();
    memset(
        ptr::addr_of_mut!(vmm_prop) as *mut c_void,
        0,
        mem::size_of::<CUmemAllocationProp_local>(),
    );
    vmm_prop.r#type = 1;
    // CU_MEM_ALLOCATION_TYPE_PINNED
    vmm_prop.location.r#type = 1;
    // CU_MEM_LOCATION_TYPE_DEVICE
    vmm_prop.location.id = dev;
    let mut vmm_gran: usize = 0;
    check!(
        cuMemGetAllocationGranularity(
            ptr::addr_of_mut!(vmm_gran),
            ptr::addr_of_mut!(vmm_prop) as *const CUmemAllocationProp_local,
            0
        ),
        c"cuMemGetAllocationGranularity(&vmm_gran, &vmm_prop, 0)".as_ptr()
    );
    let mut vmm_va: CUdeviceptr = 0;
    let mut vmm_h: CUmemGenericAllocationHandle_local = 0;
    check!(
        cuMemAddressReserve(ptr::addr_of_mut!(vmm_va), vmm_gran, 0, 0, 0),
        c"cuMemAddressReserve(&vmm_va, vmm_gran, 0, 0, 0)".as_ptr()
    );
    check!(
        cuMemCreate(
            ptr::addr_of_mut!(vmm_h),
            vmm_gran,
            ptr::addr_of_mut!(vmm_prop) as *const CUmemAllocationProp_local,
            0
        ),
        c"cuMemCreate(&vmm_h, vmm_gran, &vmm_prop, 0)".as_ptr()
    );
    check!(
        cuMemMap(vmm_va, vmm_gran, 0, vmm_h, 0),
        c"cuMemMap(vmm_va, vmm_gran, 0, vmm_h, 0)".as_ptr()
    );
    let mut vmm_acc: CUmemAccessDesc_local = mem::zeroed();
    memset(
        ptr::addr_of_mut!(vmm_acc) as *mut c_void,
        0,
        mem::size_of::<CUmemAccessDesc_local>(),
    );
    vmm_acc.location.r#type = 1;
    vmm_acc.location.id = dev;
    vmm_acc.flags = 3;
    // CU_MEM_ACCESS_FLAGS_PROT_READWRITE
    check!(
        cuMemSetAccess(
            vmm_va,
            vmm_gran,
            ptr::addr_of_mut!(vmm_acc) as *const CUmemAccessDesc_local,
            1
        ),
        c"cuMemSetAccess(vmm_va, vmm_gran, &vmm_acc, 1)".as_ptr()
    );
    let mut vmm_seed: u32 = 2290649224;
    let mut vmm_p: [*mut c_void; 3] = [
        ptr::addr_of_mut!(vmm_va) as *mut c_void,
        ptr::addr_of_mut!(n64) as *mut c_void,
        ptr::addr_of_mut!(vmm_seed) as *mut c_void,
    ];
    check!(
        cuLaunchKernel(
            kernel,
            1,
            1,
            1,
            64,
            1,
            1,
            0,
            stream,
            ptr::addr_of_mut!(vmm_p) as *mut *mut c_void,
            ptr::null_mut()
        ),
        c"cuLaunchKernel(fn, 1, 1, 1, 64, 1, 1, 0, stream, vmm_p, NULL)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut vmm_out: [u32; 64] = [0; 64];
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(vmm_out) as *mut u32 as *mut c_void,
            vmm_va,
            mem::size_of::<[u32; 64]>()
        ),
        c"cuMemcpyDtoH(vmm_out, vmm_va, sizeof(vmm_out))".as_ptr()
    );
    let mut vmm_digest: u32 = 2166136261;
    {
        let mut i: c_int = 0;
        while i < 64 {
            vmm_digest ^= vmm_out[(i) as usize];
            vmm_digest = vmm_digest.wrapping_mul(16777619);
            i += 1;
        }
    }
    check!(
        cuMemUnmap(vmm_va, vmm_gran),
        c"cuMemUnmap(vmm_va, vmm_gran)".as_ptr()
    );
    check!(cuMemRelease(vmm_h), c"cuMemRelease(vmm_h)".as_ptr());
    check!(
        cuMemAddressFree(vmm_va, vmm_gran),
        c"cuMemAddressFree(vmm_va, vmm_gran)".as_ptr()
    );
    // 1r: Stream-Ordered Memory Allocator (cuMemAllocAsync / cuMemFreeAsync)
    let mut d_async_pool: CUdeviceptr = 0;
    check!(
        cuMemAllocAsync(
            ptr::addr_of_mut!(d_async_pool),
            64 * mem::size_of::<u32>(),
            stream
        ),
        c"cuMemAllocAsync(&d_async_pool, 64 * sizeof(uint32_t), stream)".as_ptr()
    );
    let mut async_pool_seed: u32 = 2576980377;
    let mut ap_p: [*mut c_void; 3] = [
        ptr::addr_of_mut!(d_async_pool) as *mut c_void,
        ptr::addr_of_mut!(n64) as *mut c_void,
        ptr::addr_of_mut!(async_pool_seed) as *mut c_void,
    ];
    check!(
        cuLaunchKernel(
            kernel,
            1,
            1,
            1,
            64,
            1,
            1,
            0,
            stream,
            ptr::addr_of_mut!(ap_p) as *mut *mut c_void,
            ptr::null_mut()
        ),
        c"cuLaunchKernel(fn, 1, 1, 1, 64, 1, 1, 0, stream, ap_p, NULL)".as_ptr()
    );
    let mut ap_out: [u32; 64] = [0; 64];
    check!(
        cuMemcpyDtoHAsync(
            ptr::addr_of_mut!(ap_out) as *mut u32 as *mut c_void,
            d_async_pool,
            mem::size_of::<[u32; 64]>(),
            stream
        ),
        c"cuMemcpyDtoHAsync(ap_out, d_async_pool, sizeof(ap_out), stream)".as_ptr()
    );
    check!(
        cuMemFreeAsync(d_async_pool, stream),
        c"cuMemFreeAsync(d_async_pool, stream)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let mut async_pool_digest: u32 = 2166136261;
    {
        let mut i: c_int = 0;
        while i < 64 {
            async_pool_digest ^= ap_out[(i) as usize];
            async_pool_digest = async_pool_digest.wrapping_mul(16777619);
            i += 1;
        }
    }
    // 1s & 1t: Real unmodified cuBLAS SGEMM (256x256x256 FP32) +
    // FP16->FP32 Tensor Core cublasGemmEx (128x128x128) +
    // Strided Batched SGEMM (8x 64x64x64)
    let mut cublas_sgemm_digest: u32 = 0;
    let mut cublas_tensor_digest: u32 = 0;
    let mut cublas_batched_digest: u32 = 0;
    let mut cublas_ok: c_int = 0;
    let mut cublas: *mut c_void = dlopen(c"libcublas.so.11".as_ptr(), RTLD_NOW);
    if cublas.is_null() {
        cublas = dlopen(c"libcublas.so.12".as_ptr(), RTLD_NOW);
    }
    if cublas.is_null() {
        cublas = dlopen(c"libcublas.so.13".as_ptr(), RTLD_NOW);
    }
    if !cublas.is_null() {
        let cublasCreate: unsafe extern "C" fn(*mut cublasHandle_t) -> c_int =
            load_symbol(cublas, c"cublasCreate_v2".as_ptr());
        let cublasDestroy: unsafe extern "C" fn(cublasHandle_t) -> c_int =
            load_symbol(cublas, c"cublasDestroy_v2".as_ptr());
        let cublasSgemm: unsafe extern "C" fn(
            cublasHandle_t,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            *const f32,
            *const f32,
            c_int,
            *const f32,
            c_int,
            *const f32,
            *mut f32,
            c_int,
        ) -> c_int = load_symbol(cublas, c"cublasSgemm_v2".as_ptr());
        let cublasGemmEx: unsafe extern "C" fn(
            cublasHandle_t,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            *const c_void,
            *const c_void,
            c_int,
            c_int,
            *const c_void,
            c_int,
            c_int,
            *const c_void,
            *mut c_void,
            c_int,
            c_int,
            c_int,
            c_int,
        ) -> c_int = load_symbol(cublas, c"cublasGemmEx".as_ptr());
        let cublasSgemmStridedBatched: unsafe extern "C" fn(
            cublasHandle_t,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            *const f32,
            *const f32,
            c_int,
            i64,
            *const f32,
            c_int,
            i64,
            *const f32,
            *mut f32,
            c_int,
            i64,
            c_int,
        ) -> c_int = load_symbol(cublas, c"cublasSgemmStridedBatched".as_ptr());
        let mut bh: cublasHandle_t = ptr::null_mut();
        check!(
            cublasCreate(ptr::addr_of_mut!(bh)),
            c"cublasCreate(&bh)".as_ptr()
        );
        let M: c_int = 256;
        let mat_bytes: usize = (M as usize * M as usize) * mem::size_of::<f32>();
        let hA: *mut f32 = must_malloc(mat_bytes) as *mut f32;
        let hB: *mut f32 = must_malloc(mat_bytes) as *mut f32;
        let hC: *mut f32 =
            (must_calloc(M as usize * M as usize, mem::size_of::<f32>())) as *mut f32;
        {
            let mut i: c_int = 0;
            while i < M * M {
                *(hA).add((i) as usize) = (i % 17 - 8) as f32 * 0.25f32;
                *(hB).add((i) as usize) = ((i * 3) % 13 - 6) as f32 * 0.25f32;
                i += 1;
            }
        }
        let mut dA: CUdeviceptr = 0;
        let mut dB: CUdeviceptr = 0;
        let mut dC: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dA), mat_bytes),
            c"cuMemAlloc(&dA, mat_bytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dB), mat_bytes),
            c"cuMemAlloc(&dB, mat_bytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dC), mat_bytes),
            c"cuMemAlloc(&dC, mat_bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dA, hA as *const c_void, mat_bytes),
            c"cuMemcpyHtoD(dA, hA, mat_bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dB, hB as *const c_void, mat_bytes),
            c"cuMemcpyHtoD(dB, hB, mat_bytes)".as_ptr()
        );
        check!(
            cuMemsetD32(dC, 0, (M * M) as usize),
            c"cuMemsetD32(dC, 0, M * M)".as_ptr()
        );
        let mut alpha: f32 = 1.0f32;
        let mut beta: f32 = 0.0f32;
        check!(cublasSgemm(bh, 0, 0, M, M, M, ptr::addr_of_mut!(alpha) as *const f32, (dA as usize) as *const f32, M, (dB as usize) as *const f32, M, ptr::addr_of_mut!(beta) as *const f32, (dC as usize) as *mut f32, M), c"cublasSgemm(bh, 0, 0, M, M, M, &alpha, (const float *)(uintptr_t)dA, M, (const float *)(uintptr_t)dB, M, &beta, (float *)(uintptr_t)dC, M)".as_ptr());
        check!(
            cuMemcpyDtoH(hC as *mut c_void, dC, mat_bytes),
            c"cuMemcpyDtoH(hC, dC, mat_bytes)".as_ptr()
        );
        cublas_sgemm_digest = 2166136261;
        {
            let mut i: c_int = 0;
            while i < M * M {
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(*(hC).add((i) as usize)) as *const c_void,
                    4,
                );
                cublas_sgemm_digest ^= bits;
                cublas_sgemm_digest = cublas_sgemm_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        // Spot-check C[0,0] = sum_k A[0,k]*B[k,0] (column-major)
        let mut ref00: f64 = 0.0;
        {
            let mut k: c_int = 0;
            while k < M {
                ref00 += (*(hA).add((k * M) as usize)) as f64 * (*(hB).add((k) as usize)) as f64;
                k += 1;
            }
        }
        let sgemm_ok: c_int = (*(hC).add(0) == ref00 as f32) as c_int;
        check!(cuMemFree(dC), c"cuMemFree(dC)".as_ptr());
        check!(cuMemFree(dB), c"cuMemFree(dB)".as_ptr());
        check!(cuMemFree(dA), c"cuMemFree(dA)".as_ptr());
        free(hC as *mut c_void);
        free(hB as *mut c_void);
        free(hA as *mut c_void);
        // 1t-a: FP16->FP32 Tensor Core cublasGemmEx (128x128x128, all 1.0h -> all 128.0f)
        let TM: c_int = 128;
        let h16_bytes: usize = (TM as usize * TM as usize) * mem::size_of::<u16>();
        let f32_bytes: usize = (TM as usize * TM as usize) * mem::size_of::<f32>();
        let h16: *mut u16 = must_malloc(h16_bytes) as *mut u16;
        let hTC: *mut f32 =
            (must_calloc(TM as usize * TM as usize, mem::size_of::<f32>())) as *mut f32;
        {
            let mut i: c_int = 0;
            while i < TM * TM {
                *(h16).add((i) as usize) = 15360;
                i += 1;
            }
        }
        // IEEE 754 binary16 1.0
        let mut dTA: CUdeviceptr = 0;
        let mut dTB: CUdeviceptr = 0;
        let mut dTC: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dTA), h16_bytes),
            c"cuMemAlloc(&dTA, h16_bytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dTB), h16_bytes),
            c"cuMemAlloc(&dTB, h16_bytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dTC), f32_bytes),
            c"cuMemAlloc(&dTC, f32_bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dTA, h16 as *const c_void, h16_bytes),
            c"cuMemcpyHtoD(dTA, h16, h16_bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dTB, h16 as *const c_void, h16_bytes),
            c"cuMemcpyHtoD(dTB, h16, h16_bytes)".as_ptr()
        );
        check!(
            cuMemsetD32(dTC, 0, (TM * TM) as usize),
            c"cuMemsetD32(dTC, 0, TM * TM)".as_ptr()
        );
        // CUDA_R_16F=2, CUDA_R_32F=0, CUBLAS_GEMM_DEFAULT_TENSOR_OP=99
        check!(cublasGemmEx(bh, 0, 0, TM, TM, TM, ptr::addr_of_mut!(alpha) as *const c_void, (dTA as usize) as *const c_void, 2, TM, (dTB as usize) as *const c_void, 2, TM, ptr::addr_of_mut!(beta) as *const c_void, (dTC as usize) as *mut c_void, 0, TM, 0, 99), c"cublasGemmEx(bh, 0, 0, TM, TM, TM, &alpha, (const void *)(uintptr_t)dTA, 2, TM, (const void *)(uintptr_t)dTB, 2, TM, &beta, (void *)(uintptr_t)dTC, 0, TM, 0, 99)".as_ptr());
        check!(
            cuMemcpyDtoH(hTC as *mut c_void, dTC, f32_bytes),
            c"cuMemcpyDtoH(hTC, dTC, f32_bytes)".as_ptr()
        );
        cublas_tensor_digest = 2166136261;
        let mut tensor_ok: c_int = 1;
        {
            let mut i: c_int = 0;
            while i < TM * TM {
                if *(hTC).add((i) as usize) != 128.0f32 {
                    tensor_ok = 0;
                }
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(*(hTC).add((i) as usize)) as *const c_void,
                    4,
                );
                cublas_tensor_digest ^= bits;
                cublas_tensor_digest = cublas_tensor_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(cuMemFree(dTC), c"cuMemFree(dTC)".as_ptr());
        check!(cuMemFree(dTB), c"cuMemFree(dTB)".as_ptr());
        check!(cuMemFree(dTA), c"cuMemFree(dTA)".as_ptr());
        free(hTC as *mut c_void);
        free(h16 as *mut c_void);
        // 1t-b: Strided Batched SGEMM (batch=8, 64x64x64)
        let BM: c_int = 64;
        let BATCH: c_int = 8;
        let b_elems: usize = (BATCH as usize * BM as usize) * BM as usize;
        let b_bytes: usize = b_elems * mem::size_of::<f32>();
        let hbA: *mut f32 = must_malloc(b_bytes) as *mut f32;
        let hbB: *mut f32 = must_malloc(b_bytes) as *mut f32;
        let hbC: *mut f32 = (must_calloc(b_elems, mem::size_of::<f32>())) as *mut f32;
        {
            let mut i: usize = 0;
            while i < b_elems {
                *(hbA).add(i) = 1.0f32;
                *(hbB).add(i) = (i / (BM * BM) as usize + 1) as f32;
                i += 1;
            }
        }
        let mut dbA: CUdeviceptr = 0;
        let mut dbB: CUdeviceptr = 0;
        let mut dbC: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dbA), b_bytes),
            c"cuMemAlloc(&dbA, b_bytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dbB), b_bytes),
            c"cuMemAlloc(&dbB, b_bytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dbC), b_bytes),
            c"cuMemAlloc(&dbC, b_bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dbA, hbA as *const c_void, b_bytes),
            c"cuMemcpyHtoD(dbA, hbA, b_bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dbB, hbB as *const c_void, b_bytes),
            c"cuMemcpyHtoD(dbB, hbB, b_bytes)".as_ptr()
        );
        check!(
            cuMemsetD32(dbC, 0, b_elems),
            c"cuMemsetD32(dbC, 0, b_elems)".as_ptr()
        );
        let stride: i64 = BM as i64 * BM as i64;
        check!(cublasSgemmStridedBatched(bh, 0, 0, BM, BM, BM, ptr::addr_of_mut!(alpha) as *const f32, (dbA as usize) as *const f32, BM, stride, (dbB as usize) as *const f32, BM, stride, ptr::addr_of_mut!(beta) as *const f32, (dbC as usize) as *mut f32, BM, stride, BATCH), c"cublasSgemmStridedBatched(bh, 0, 0, BM, BM, BM, &alpha, (const float *)(uintptr_t)dbA, BM, stride, (const float *)(uintptr_t)dbB, BM, stride, &beta, (float *)(uintptr_t)dbC, BM, stride, BATCH)".as_ptr());
        check!(
            cuMemcpyDtoH(hbC as *mut c_void, dbC, b_bytes),
            c"cuMemcpyDtoH(hbC, dbC, b_bytes)".as_ptr()
        );
        cublas_batched_digest = 2166136261;
        let mut batched_ok: c_int = 1;
        {
            let mut b: c_int = 0;
            while b < BATCH {
                let exp_v: f32 = (BM * (b + 1)) as f32;
                {
                    let mut i: c_int = 0;
                    while i < BM * BM {
                        let mut v: f32 = *(hbC).add(((b * BM) * BM + i) as usize);
                        if v != exp_v {
                            batched_ok = 0;
                        }
                        let mut bits: u32 = 0;
                        memcpy(
                            ptr::addr_of_mut!(bits) as *mut c_void,
                            ptr::addr_of_mut!(v) as *const c_void,
                            4,
                        );
                        cublas_batched_digest ^= bits;
                        cublas_batched_digest = cublas_batched_digest.wrapping_mul(16777619);
                        i += 1;
                    }
                }
                b += 1;
            }
        }
        check!(cuMemFree(dbC), c"cuMemFree(dbC)".as_ptr());
        check!(cuMemFree(dbB), c"cuMemFree(dbB)".as_ptr());
        check!(cuMemFree(dbA), c"cuMemFree(dbA)".as_ptr());
        free(hbC as *mut c_void);
        free(hbB as *mut c_void);
        free(hbA as *mut c_void);
        cublas_ok = (((sgemm_ok != 0) && (tensor_ok != 0)) && (batched_ok != 0)) as c_int;
        check!(cublasDestroy(bh), c"cublasDestroy(bh)".as_ptr());
    }
    // 1u: Real unmodified cuFFT (1024-pt 1D + 64x64 2D C2C forward + inverse round-trip)
    let mut cufft_digest: u32 = 0;
    let mut cufft2d_digest: u32 = 0;
    let mut cufft_ok: c_int = 0;
    let mut cufft2d_ok: c_int = 0;
    let mut cufft: *mut c_void = dlopen(c"libcufft.so.10".as_ptr(), RTLD_NOW);
    if cufft.is_null() {
        cufft = dlopen(c"libcufft.so.11".as_ptr(), RTLD_NOW);
    }
    if cufft.is_null() {
        cufft = dlopen(c"libcufft.so.12".as_ptr(), RTLD_NOW);
    }
    if !cufft.is_null() {
        let cufftPlan1d: unsafe extern "C" fn(*mut cufftHandle, c_int, c_int, c_int) -> c_int =
            load_symbol(cufft, c"cufftPlan1d".as_ptr());
        let cufftPlan2d: unsafe extern "C" fn(*mut cufftHandle, c_int, c_int, c_int) -> c_int =
            load_symbol(cufft, c"cufftPlan2d".as_ptr());
        let cufftExecC2C: unsafe extern "C" fn(
            cufftHandle,
            *mut c_void,
            *mut c_void,
            c_int,
        ) -> c_int = load_symbol(cufft, c"cufftExecC2C".as_ptr());
        let cufftDestroy: unsafe extern "C" fn(cufftHandle) -> c_int =
            load_symbol(cufft, c"cufftDestroy".as_ptr());
        let FN: c_int = 1024;
        let fbytes: usize = (FN as usize * 2) * mem::size_of::<f32>();
        let h_in: *mut f32 = must_malloc(fbytes) as *mut f32;
        let h_fwd: *mut f32 = (must_calloc(FN as usize * 2, mem::size_of::<f32>())) as *mut f32;
        let h_inv: *mut f32 = (must_calloc(FN as usize * 2, mem::size_of::<f32>())) as *mut f32;
        {
            let mut i: c_int = 0;
            while i < FN {
                *(h_in).add((2 * i) as usize) = (i % 16 - 8) as f32 * 0.25f32;
                *(h_in).add((2 * i + 1) as usize) = ((i * 5) % 11 - 5) as f32 * 0.25f32;
                i += 1;
            }
        }
        let mut d_fft: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_fft), fbytes),
            c"cuMemAlloc(&d_fft, fbytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(d_fft, h_in as *const c_void, fbytes),
            c"cuMemcpyHtoD(d_fft, h_in, fbytes)".as_ptr()
        );
        let mut plan: cufftHandle = 0;
        check!(
            cufftPlan1d(ptr::addr_of_mut!(plan), FN, 41, 1),
            c"cufftPlan1d(&plan, FN, 0x29 , 1)".as_ptr()
        );
        // CUFFT_C2C
        check!(
            cufftExecC2C(
                plan,
                (d_fft as usize) as *mut c_void,
                (d_fft as usize) as *mut c_void,
                -1
            ),
            c"cufftExecC2C(plan, (void *)(uintptr_t)d_fft, (void *)(uintptr_t)d_fft, -1 )".as_ptr()
        );
        // CUFFT_FORWARD
        check!(
            cuMemcpyDtoH(h_fwd as *mut c_void, d_fft, fbytes),
            c"cuMemcpyDtoH(h_fwd, d_fft, fbytes)".as_ptr()
        );
        cufft_digest = 2166136261;
        {
            let mut i: c_int = 0;
            while i < FN * 2 {
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(*(h_fwd).add((i) as usize)) as *const c_void,
                    4,
                );
                cufft_digest ^= bits;
                cufft_digest = cufft_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(
            cufftExecC2C(
                plan,
                (d_fft as usize) as *mut c_void,
                (d_fft as usize) as *mut c_void,
                1
            ),
            c"cufftExecC2C(plan, (void *)(uintptr_t)d_fft, (void *)(uintptr_t)d_fft, 1 )".as_ptr()
        );
        // CUFFT_INVERSE
        check!(
            cuMemcpyDtoH(h_inv as *mut c_void, d_fft, fbytes),
            c"cuMemcpyDtoH(h_inv, d_fft, fbytes)".as_ptr()
        );
        let mut rt_ok: c_int = 1;
        {
            let mut i: c_int = 0;
            while i < FN * 2 {
                let mut diff: f32 =
                    *(h_inv).add((i) as usize) / FN as f32 - *(h_in).add((i) as usize);
                if diff < 0.0f32 {
                    diff = -(diff);
                }
                if !(diff < 0.00100000005f32) {
                    rt_ok = 0;
                }
                i += 1;
            }
        }
        cufft_ok = rt_ok;
        check!(cufftDestroy(plan), c"cufftDestroy(plan)".as_ptr());
        check!(cuCtxSetCurrent(ctx), c"cuCtxSetCurrent(ctx)".as_ptr());
        check!(cuMemFree(d_fft), c"cuMemFree(d_fft)".as_ptr());
        free(h_inv as *mut c_void);
        free(h_fwd as *mut c_void);
        free(h_in as *mut c_void);
        // 2D 64x64 C2C FFT forward + inverse round-trip
        let NX: c_int = 64;
        let NY: c_int = 64;
        let N2: c_int = NX * NY;
        let f2bytes: usize = (N2 as usize * 2) * mem::size_of::<f32>();
        let h2_in: *mut f32 = must_malloc(f2bytes) as *mut f32;
        let h2_fwd: *mut f32 = (must_calloc(N2 as usize * 2, mem::size_of::<f32>())) as *mut f32;
        let h2_inv: *mut f32 = (must_calloc(N2 as usize * 2, mem::size_of::<f32>())) as *mut f32;
        {
            let mut i: c_int = 0;
            while i < N2 {
                *(h2_in).add((2 * i) as usize) = (i % 13 - 6) as f32 * 0.25f32;
                *(h2_in).add((2 * i + 1) as usize) = ((i * 7) % 9 - 4) as f32 * 0.25f32;
                i += 1;
            }
        }
        let mut d_fft2: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_fft2), f2bytes),
            c"cuMemAlloc(&d_fft2, f2bytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(d_fft2, h2_in as *const c_void, f2bytes),
            c"cuMemcpyHtoD(d_fft2, h2_in, f2bytes)".as_ptr()
        );
        let mut plan2: cufftHandle = 0;
        check!(
            cufftPlan2d(ptr::addr_of_mut!(plan2), NX, NY, 41),
            c"cufftPlan2d(&plan2, NX, NY, 0x29 )".as_ptr()
        );
        // CUFFT_C2C
        check!(
            cufftExecC2C(
                plan2,
                (d_fft2 as usize) as *mut c_void,
                (d_fft2 as usize) as *mut c_void,
                -1
            ),
            c"cufftExecC2C(plan2, (void *)(uintptr_t)d_fft2, (void *)(uintptr_t)d_fft2, -1)"
                .as_ptr()
        );
        check!(
            cuMemcpyDtoH(h2_fwd as *mut c_void, d_fft2, f2bytes),
            c"cuMemcpyDtoH(h2_fwd, d_fft2, f2bytes)".as_ptr()
        );
        cufft2d_digest = 2166136261;
        {
            let mut i: c_int = 0;
            while i < N2 * 2 {
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(*(h2_fwd).add((i) as usize)) as *const c_void,
                    4,
                );
                cufft2d_digest ^= bits;
                cufft2d_digest = cufft2d_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(
            cufftExecC2C(
                plan2,
                (d_fft2 as usize) as *mut c_void,
                (d_fft2 as usize) as *mut c_void,
                1
            ),
            c"cufftExecC2C(plan2, (void *)(uintptr_t)d_fft2, (void *)(uintptr_t)d_fft2, 1)"
                .as_ptr()
        );
        check!(
            cuMemcpyDtoH(h2_inv as *mut c_void, d_fft2, f2bytes),
            c"cuMemcpyDtoH(h2_inv, d_fft2, f2bytes)".as_ptr()
        );
        let mut rt2_ok: c_int = 1;
        {
            let mut i: c_int = 0;
            while i < N2 * 2 {
                let mut diff: f32 =
                    *(h2_inv).add((i) as usize) / N2 as f32 - *(h2_in).add((i) as usize);
                if diff < 0.0f32 {
                    diff = -(diff);
                }
                if !(diff < 0.00999999977f32) {
                    rt2_ok = 0;
                }
                i += 1;
            }
        }
        cufft2d_ok = rt2_ok;
        check!(cufftDestroy(plan2), c"cufftDestroy(plan2)".as_ptr());
        check!(cuCtxSetCurrent(ctx), c"cuCtxSetCurrent(ctx)".as_ptr());
        check!(cuMemFree(d_fft2), c"cuMemFree(d_fft2)".as_ptr());
        free(h2_inv as *mut c_void);
        free(h2_fwd as *mut c_void);
        free(h2_in as *mut c_void);
    }
    // 1v: Real unmodified libcurand.so.10 (4096-float Philox4x32-10 uniform PRNG)
    let mut curand_digest: u32 = 0;
    let mut curand_ok: c_int = 0;
    let curand: *mut c_void = dlopen(c"libcurand.so.10".as_ptr(), RTLD_NOW);
    if !curand.is_null() {
        let curandCreateGenerator: unsafe extern "C" fn(*mut curandGenerator_t, c_int) -> c_int =
            load_symbol(curand, c"curandCreateGenerator".as_ptr());
        let curandSetSeed: unsafe extern "C" fn(curandGenerator_t, u64) -> c_int =
            load_symbol(curand, c"curandSetPseudoRandomGeneratorSeed".as_ptr());
        let curandGenerateUniform: unsafe extern "C" fn(
            curandGenerator_t,
            *mut f32,
            usize,
        ) -> c_int = load_symbol(curand, c"curandGenerateUniform".as_ptr());
        let curandDestroyGenerator: unsafe extern "C" fn(curandGenerator_t) -> c_int =
            load_symbol(curand, c"curandDestroyGenerator".as_ptr());
        let RN: usize = 4096;
        let rbytes: usize = RN * mem::size_of::<f32>();
        let h_rng: *mut f32 = (must_calloc(RN, mem::size_of::<f32>())) as *mut f32;
        let mut d_rng: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_rng), rbytes),
            c"cuMemAlloc(&d_rng, rbytes)".as_ptr()
        );
        let mut generator: curandGenerator_t = ptr::null_mut();
        check!(
            curandCreateGenerator(ptr::addr_of_mut!(generator), 161),
            c"curandCreateGenerator(&gen, 161 )".as_ptr()
        );
        // CURAND_RNG_PSEUDO_PHILOX4_32_10
        check!(
            curandSetSeed(generator, 1476491268),
            c"curandSetSeed(gen, 0x58017804ULL)".as_ptr()
        );
        check!(
            curandGenerateUniform(generator, (d_rng as usize) as *mut f32, RN),
            c"curandGenerateUniform(gen, (float *)(uintptr_t)d_rng, RN)".as_ptr()
        );
        check!(
            cuMemcpyDtoH(h_rng as *mut c_void, d_rng, rbytes),
            c"cuMemcpyDtoH(h_rng, d_rng, rbytes)".as_ptr()
        );
        curand_digest = 2166136261;
        let mut range_ok: c_int = 1;
        let mut sum: f64 = 0.0;
        {
            let mut i: usize = 0;
            while i < RN {
                let mut v: f32 = *(h_rng).add(i);
                if !((v > 0.0f32) && (v <= 1.0f32)) {
                    range_ok = 0;
                }
                sum += v as f64;
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(v) as *const c_void,
                    4,
                );
                curand_digest ^= bits;
                curand_digest = curand_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        let mean: f64 = sum / RN as f64;
        curand_ok = (((range_ok != 0) && (mean > 0.45000000000000001))
            && (mean < 0.55000000000000004)) as c_int;
        check!(
            curandDestroyGenerator(generator),
            c"curandDestroyGenerator(gen)".as_ptr()
        );
        check!(cuCtxSetCurrent(ctx), c"cuCtxSetCurrent(ctx)".as_ptr());
        check!(cuMemFree(d_rng), c"cuMemFree(d_rng)".as_ptr());
        free(h_rng as *mut c_void);
    }
    // 1w: Real unmodified libcublasLt.so.11 (128x128x128 FP32 cublasLtMatmul)
    let mut cublaslt_digest: u32 = 0;
    let mut cublaslt_ok: c_int = 0;
    let mut cublaslt: *mut c_void = dlopen(c"libcublasLt.so.11".as_ptr(), RTLD_NOW);
    if cublaslt.is_null() {
        cublaslt = dlopen(c"libcublasLt.so.12".as_ptr(), RTLD_NOW);
    }
    if cublaslt.is_null() {
        cublaslt = dlopen(c"libcublasLt.so.13".as_ptr(), RTLD_NOW);
    }
    if !cublaslt.is_null() {
        let ltCreate: unsafe extern "C" fn(*mut cublasLtHandle_t) -> c_int =
            load_symbol(cublaslt, c"cublasLtCreate".as_ptr());
        let ltDestroy: unsafe extern "C" fn(cublasLtHandle_t) -> c_int =
            load_symbol(cublaslt, c"cublasLtDestroy".as_ptr());
        let ltDescCreate: unsafe extern "C" fn(*mut cublasLtMatmulDesc_t, c_int, c_int) -> c_int =
            load_symbol(cublaslt, c"cublasLtMatmulDescCreate".as_ptr());
        let ltDescDestroy: unsafe extern "C" fn(cublasLtMatmulDesc_t) -> c_int =
            load_symbol(cublaslt, c"cublasLtMatmulDescDestroy".as_ptr());
        let ltLayoutCreate: unsafe extern "C" fn(
            *mut cublasLtMatrixLayout_t,
            c_int,
            u64,
            u64,
            i64,
        ) -> c_int = load_symbol(cublaslt, c"cublasLtMatrixLayoutCreate".as_ptr());
        let ltLayoutDestroy: unsafe extern "C" fn(cublasLtMatrixLayout_t) -> c_int =
            load_symbol(cublaslt, c"cublasLtMatrixLayoutDestroy".as_ptr());
        let ltMatmul: unsafe extern "C" fn(
            cublasLtHandle_t,
            cublasLtMatmulDesc_t,
            *const c_void,
            *const c_void,
            cublasLtMatrixLayout_t,
            *const c_void,
            cublasLtMatrixLayout_t,
            *const c_void,
            *const c_void,
            cublasLtMatrixLayout_t,
            *mut c_void,
            cublasLtMatrixLayout_t,
            *const c_void,
            *mut c_void,
            usize,
            CUstream,
        ) -> c_int = load_symbol(cublaslt, c"cublasLtMatmul".as_ptr());
        let LM: c_int = 128;
        let lbytes: usize = (LM as usize * LM as usize) * mem::size_of::<f32>();
        let hlA: *mut f32 = must_malloc(lbytes) as *mut f32;
        let hlB: *mut f32 = must_malloc(lbytes) as *mut f32;
        let hlC: *mut f32 =
            (must_calloc(LM as usize * LM as usize, mem::size_of::<f32>())) as *mut f32;
        {
            let mut i: c_int = 0;
            while i < LM * LM {
                *(hlA).add((i) as usize) = 1.0f32;
                *(hlB).add((i) as usize) = 2.0f32;
                i += 1;
            }
        }
        let mut dlA: CUdeviceptr = 0;
        let mut dlB: CUdeviceptr = 0;
        let mut dlC: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dlA), lbytes),
            c"cuMemAlloc(&dlA, lbytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dlB), lbytes),
            c"cuMemAlloc(&dlB, lbytes)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dlC), lbytes),
            c"cuMemAlloc(&dlC, lbytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dlA, hlA as *const c_void, lbytes),
            c"cuMemcpyHtoD(dlA, hlA, lbytes)".as_ptr()
        );
        check!(
            cuMemcpyHtoD(dlB, hlB as *const c_void, lbytes),
            c"cuMemcpyHtoD(dlB, hlB, lbytes)".as_ptr()
        );
        check!(
            cuMemsetD32(dlC, 0, (LM * LM) as usize),
            c"cuMemsetD32(dlC, 0, LM * LM)".as_ptr()
        );
        let mut lth: cublasLtHandle_t = ptr::null_mut();
        let mut desc: cublasLtMatmulDesc_t = ptr::null_mut();
        let mut layA: cublasLtMatrixLayout_t = ptr::null_mut();
        let mut layB: cublasLtMatrixLayout_t = ptr::null_mut();
        let mut layC: cublasLtMatrixLayout_t = ptr::null_mut();
        check!(ltCreate(ptr::addr_of_mut!(lth)), c"ltCreate(&lth)".as_ptr());
        check!(
            ltDescCreate(ptr::addr_of_mut!(desc), 68, 0),
            c"ltDescCreate(&desc, 68 , 0 )".as_ptr()
        );
        // CUBLAS_COMPUTE_32F
        // CUDA_R_32F
        check!(
            ltLayoutCreate(ptr::addr_of_mut!(layA), 0, LM as u64, LM as u64, LM as i64),
            c"ltLayoutCreate(&layA, 0, LM, LM, LM)".as_ptr()
        );
        check!(
            ltLayoutCreate(ptr::addr_of_mut!(layB), 0, LM as u64, LM as u64, LM as i64),
            c"ltLayoutCreate(&layB, 0, LM, LM, LM)".as_ptr()
        );
        check!(
            ltLayoutCreate(ptr::addr_of_mut!(layC), 0, LM as u64, LM as u64, LM as i64),
            c"ltLayoutCreate(&layC, 0, LM, LM, LM)".as_ptr()
        );
        let mut lalpha: f32 = 1.0f32;
        let mut lbeta: f32 = 0.0f32;
        check!(ltMatmul(lth, desc, ptr::addr_of_mut!(lalpha) as *const c_void, (dlA as usize) as *const c_void, layA, (dlB as usize) as *const c_void, layB, ptr::addr_of_mut!(lbeta) as *const c_void, (dlC as usize) as *const c_void, layC, (dlC as usize) as *mut c_void, layC, ptr::null(), ptr::null_mut(), 0, ptr::null_mut()), c"ltMatmul(lth, desc, &lalpha, (const void *)(uintptr_t)dlA, layA, (const void *)(uintptr_t)dlB, layB, &lbeta, (const void *)(uintptr_t)dlC, layC, (void *)(uintptr_t)dlC, layC, NULL, NULL, 0, NULL)".as_ptr());
        check!(
            cuMemcpyDtoH(hlC as *mut c_void, dlC, lbytes),
            c"cuMemcpyDtoH(hlC, dlC, lbytes)".as_ptr()
        );
        cublaslt_digest = 2166136261;
        let mut lt_ok: c_int = 1;
        {
            let mut i: c_int = 0;
            while i < LM * LM {
                if *(hlC).add((i) as usize) != 256.0f32 {
                    lt_ok = 0;
                }
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(*(hlC).add((i) as usize)) as *const c_void,
                    4,
                );
                cublaslt_digest ^= bits;
                cublaslt_digest = cublaslt_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        cublaslt_ok = lt_ok;
        check!(ltLayoutDestroy(layC), c"ltLayoutDestroy(layC)".as_ptr());
        check!(ltLayoutDestroy(layB), c"ltLayoutDestroy(layB)".as_ptr());
        check!(ltLayoutDestroy(layA), c"ltLayoutDestroy(layA)".as_ptr());
        check!(ltDescDestroy(desc), c"ltDescDestroy(desc)".as_ptr());
        check!(ltDestroy(lth), c"ltDestroy(lth)".as_ptr());
        check!(cuCtxSetCurrent(ctx), c"cuCtxSetCurrent(ctx)".as_ptr());
        check!(cuMemFree(dlC), c"cuMemFree(dlC)".as_ptr());
        check!(cuMemFree(dlB), c"cuMemFree(dlB)".as_ptr());
        check!(cuMemFree(dlA), c"cuMemFree(dlA)".as_ptr());
        free(hlC as *mut c_void);
        free(hlB as *mut c_void);
        free(hlA as *mut c_void);
    }
    // 1i: Context stack (cuCtxPopCurrent / cuCtxGetCurrent / cuCtxPushCurrent) + UUID + Pointer + EventQuery + Error-code parity
    let mut uuid_bytes: [u8; 16] = [0; 16];
    memset(
        ptr::addr_of_mut!(uuid_bytes) as *mut u8 as *mut c_void,
        0,
        mem::size_of::<[u8; 16]>(),
    );
    check!(
        cuDeviceGetUuid(ptr::addr_of_mut!(uuid_bytes) as *mut u8, dev),
        c"cuDeviceGetUuid(uuid_bytes, dev)".as_ptr()
    );
    let mut uuid_hex: [c_char; 33] = [0; 33];
    {
        let mut i: c_int = 0;
        while i < 16 {
            snprintf(
                (ptr::addr_of_mut!(uuid_hex) as *mut c_char).offset((i * 2) as isize),
                mem::size_of::<[c_char; 33]>() - (i * 2) as usize,
                c"%02x".as_ptr(),
                ((uuid_bytes[(i) as usize]) as c_int) as c_int,
            );
            i += 1;
        }
    }
    uuid_hex[32] = 0 as c_char;
    let mut ptr_mem_type: c_uint = 0;
    let mut ptr_dev_addr: CUdeviceptr = 0;
    check!(
        cuPointerGetAttribute(ptr::addr_of_mut!(ptr_mem_type) as *mut c_void, 2, d_buf),
        c"cuPointerGetAttribute(&ptr_mem_type, 2 , d_buf)".as_ptr()
    );
    // CU_POINTER_ATTRIBUTE_MEMORY_TYPE
    check!(
        cuPointerGetAttribute(ptr::addr_of_mut!(ptr_dev_addr) as *mut c_void, 3, d_buf),
        c"cuPointerGetAttribute(&ptr_dev_addr, 3 , d_buf)".as_ptr()
    );
    // CU_POINTER_ATTRIBUTE_DEVICE_POINTER
    let ptr_attr_ok: c_int = ((ptr_mem_type == 2) && (ptr_dev_addr == d_buf)) as c_int;
    check!(
        cuEventRecord(ev, stream),
        c"cuEventRecord(ev, stream)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let event_query_ok: c_int = (cuEventQuery(ev) == 0) as c_int;
    // 1x (v14): cuLaunchHostFunc + cuMemHostRegister + cuMemGetAddressRange + cuCtxGetLimit/cuFuncGetAttribute + cuMemAllocManaged
    let mut host_cb_val: u32 = 0;
    check!(
        cuLaunchHostFunc(
            stream,
            Some(host_func_cb),
            ptr::addr_of_mut!(host_cb_val) as *mut c_void
        ),
        c"cuLaunchHostFunc(stream, host_func_cb, &host_cb_val)".as_ptr()
    );
    check!(
        cuStreamSynchronize(stream),
        c"cuStreamSynchronize(stream)".as_ptr()
    );
    let host_func_ok: c_int = (host_cb_val == 1515852340) as c_int;
    let mut host_reg_ok: c_int = 0;
    {
        let mut reg_src: *mut c_void = ptr::null_mut();
        let mut reg_dst: *mut c_void = ptr::null_mut();
        if (posix_memalign(ptr::addr_of_mut!(reg_src), 4096, 8192) == 0)
            && (posix_memalign(ptr::addr_of_mut!(reg_dst), 4096, 8192) == 0)
        {
            let s32: *mut u32 = reg_src as *mut u32;
            let d32: *mut u32 = reg_dst as *mut u32;
            {
                let mut i: usize = 0;
                while i < 2048 {
                    *(s32).add(i) = 2768240640 ^ (i * 131) as u32;
                    *(d32).add(i) = 0;
                    i += 1;
                }
            }
            check!(
                cuMemHostRegister(reg_src, 8192, 0),
                c"cuMemHostRegister(reg_src, 8192, 0)".as_ptr()
            );
            check!(
                cuMemHostRegister(reg_dst, 8192, 0),
                c"cuMemHostRegister(reg_dst, 8192, 0)".as_ptr()
            );
            let mut d_reg: CUdeviceptr = 0;
            check!(
                cuMemAlloc(ptr::addr_of_mut!(d_reg), 8192),
                c"cuMemAlloc(&d_reg, 8192)".as_ptr()
            );
            check!(
                cuMemcpyHtoDAsync(d_reg, reg_src as *const c_void, 8192, stream),
                c"cuMemcpyHtoDAsync(d_reg, reg_src, 8192, stream)".as_ptr()
            );
            check!(
                cuMemcpyDtoHAsync(reg_dst, d_reg, 8192, stream),
                c"cuMemcpyDtoHAsync(reg_dst, d_reg, 8192, stream)".as_ptr()
            );
            check!(
                cuStreamSynchronize(stream),
                c"cuStreamSynchronize(stream)".as_ptr()
            );
            host_reg_ok =
                (memcmp(reg_src as *const c_void, reg_dst as *const c_void, 8192) == 0) as c_int;
            check!(cuMemFree(d_reg), c"cuMemFree(d_reg)".as_ptr());
            check!(
                cuMemHostUnregister(reg_dst),
                c"cuMemHostUnregister(reg_dst)".as_ptr()
            );
            check!(
                cuMemHostUnregister(reg_src),
                c"cuMemHostUnregister(reg_src)".as_ptr()
            );
        }
        free(reg_dst);
        free(reg_src);
    }
    let mut ar_base: CUdeviceptr = 0;
    let mut ar_size: usize = 0;
    check!(
        cuMemGetAddressRange(
            ptr::addr_of_mut!(ar_base),
            ptr::addr_of_mut!(ar_size),
            d_buf + 128
        ),
        c"cuMemGetAddressRange(&ar_base, &ar_size, d_buf + 128)".as_ptr()
    );
    let addr_range_ok: c_int = ((ar_base == d_buf) && (ar_size >= 4096)) as c_int;
    let mut lim_printf: usize = 0;
    let mut lim_malloc: usize = 0;
    let mut lim_malloc_after: usize = 0;
    check!(
        cuCtxGetLimit(ptr::addr_of_mut!(lim_printf), 1),
        c"cuCtxGetLimit(&lim_printf, 1 )".as_ptr()
    );
    // CU_LIMIT_PRINTF_FIFO_SIZE
    check!(
        cuCtxGetLimit(ptr::addr_of_mut!(lim_malloc), 2),
        c"cuCtxGetLimit(&lim_malloc, 2 )".as_ptr()
    );
    // CU_LIMIT_MALLOC_HEAP_SIZE
    check!(
        cuCtxSetLimit(2, ((16 * 1024) * 1024) as usize),
        c"cuCtxSetLimit(2, 16u * 1024u * 1024u)".as_ptr()
    );
    check!(
        cuCtxGetLimit(ptr::addr_of_mut!(lim_malloc_after), 2),
        c"cuCtxGetLimit(&lim_malloc_after, 2)".as_ptr()
    );
    let mut fn_max_threads: c_int = 0;
    let mut fn_num_regs: c_int = 0;
    check!(
        cuFuncGetAttribute(ptr::addr_of_mut!(fn_max_threads), 0, kernel),
        c"cuFuncGetAttribute(&fn_max_threads, 0 , fn)".as_ptr()
    );
    // CU_FUNC_ATTRIBUTE_MAX_THREADS_PER_BLOCK
    check!(
        cuFuncGetAttribute(ptr::addr_of_mut!(fn_num_regs), 4, kernel),
        c"cuFuncGetAttribute(&fn_num_regs, 4 , fn)".as_ptr()
    );
    // CU_FUNC_ATTRIBUTE_NUM_REGS
    let ctx_func_attr_ok: c_int = (((((lim_printf > 0) && (lim_malloc > 0))
        && (lim_malloc_after >= ((16 * 1024) * 1024) as usize))
        && (fn_max_threads > 0))
        && (fn_num_regs > 0)) as c_int;
    let mut uvm_managed_ok: c_int = 0;
    let mut uvm_managed_digest: u32 = 0;
    {
        let mut d_uvm: CUdeviceptr = 0;
        let ur: CUresult = cuMemAllocManaged(ptr::addr_of_mut!(d_uvm), 65536, 1);
        if (ur == 0) && (d_uvm != 0) {
            let mut mod_uvm: CUmodule = ptr::null_mut();
            let mut fn_uvm: CUfunction = ptr::null_mut();
            check!(
                cuModuleLoadData(
                    ptr::addr_of_mut!(mod_uvm),
                    ptx_shmem_atomic.as_ptr() as *const c_void
                ),
                c"cuModuleLoadData(&mod_uvm, PTX_SHMEM_ATOMIC)".as_ptr()
            );
            check!(
                cuModuleGetFunction(
                    ptr::addr_of_mut!(fn_uvm),
                    mod_uvm,
                    c"shmem_atomic_sum".as_ptr()
                ),
                c"cuModuleGetFunction(&fn_uvm, mod_uvm, \"shmem_atomic_sum\")".as_ptr()
            );
            let uptr: *mut u32 = (d_uvm as usize) as *mut u32;
            {
                let mut i: usize = 0;
                while i < 65 {
                    *(uptr).add(i) = 0;
                    i += 1;
                }
            }
            let mut uvm_scale: u32 = 7;
            let mut uvm_params: [*mut c_void; 2] = [
                ptr::addr_of_mut!(d_uvm) as *mut c_void,
                ptr::addr_of_mut!(uvm_scale) as *mut c_void,
            ];
            check!(
                cuLaunchKernel(
                    fn_uvm,
                    64,
                    1,
                    1,
                    256,
                    1,
                    1,
                    0,
                    ptr::null_mut(),
                    ptr::addr_of_mut!(uvm_params) as *mut *mut c_void,
                    ptr::null_mut()
                ),
                c"cuLaunchKernel(fn_uvm, 64, 1, 1, 256, 1, 1, 0, NULL, uvm_params, NULL)".as_ptr()
            );
            check!(cuCtxSynchronize(), c"cuCtxSynchronize()".as_ptr());
            check!(cuModuleUnload(mod_uvm), c"cuModuleUnload(mod_uvm)".as_ptr());
            uvm_managed_digest = 2166136261;
            {
                let mut i: usize = 0;
                while i < 65 {
                    uvm_managed_digest ^= *(uptr).add(i);
                    uvm_managed_digest = uvm_managed_digest.wrapping_mul(16777619);
                    i += 1;
                }
            }
            // Expected total: 64 blocks * 256 threads * (avg tid 127.5 + avg cta 31.5 + 7) = 16384 * 166 = 2719744
            uvm_managed_ok = (*(uptr).add(0) == 2719744) as c_int;
            if concurrent_managed != 0 {
                check!(
                    cuMemAdvise(d_uvm, 65536, 3, dev),
                    c"cuMemAdvise(d_uvm, 65536, 3 , dev)".as_ptr()
                );
                // CU_MEM_ADVISE_SET_PREFERRED_LOCATION
                check!(
                    cuMemAdvise(d_uvm, 65536, 5, dev),
                    c"cuMemAdvise(d_uvm, 65536, 5 , dev)".as_ptr()
                );
                // CU_MEM_ADVISE_SET_ACCESSED_BY
                check!(
                    cuMemPrefetchAsync(d_uvm, 65536, dev, stream),
                    c"cuMemPrefetchAsync(d_uvm, 65536, dev, stream)".as_ptr()
                );
                check!(
                    cuStreamSynchronize(stream),
                    c"cuStreamSynchronize(stream)".as_ptr()
                );
            }
            check!(cuMemFree(d_uvm), c"cuMemFree(d_uvm)".as_ptr());
        } else {
            fprintf(
                stderr,
                c"uvm_managed_alloc_status=%d\n".as_ptr(),
                (ur) as CUresult,
            );
        }
    }
    // 1y (v15): cuModuleGetGlobal_v2 + 2D CUDA Array & Texture Object (tex.2d.v4.f32.f32)
    let mut global_sym_ok: c_int = 0;
    let mut global_sym_digest: u32 = 0;
    let mut tex2d_ok: c_int = 0;
    let mut tex2d_digest: u32 = 0;
    let mut surf3d_ok: c_int = 0;
    let mut surf3d_digest: u32 = 0;
    {
        let mut mod_gt: CUmodule = ptr::null_mut();
        let mut fn_glob: CUfunction = ptr::null_mut();
        let mut fn_tex: CUfunction = ptr::null_mut();
        check!(
            cuModuleLoadData(
                ptr::addr_of_mut!(mod_gt),
                ptx_global_and_tex.as_ptr() as *const c_void
            ),
            c"cuModuleLoadData(&mod_gt, PTX_GLOBAL_AND_TEX)".as_ptr()
        );
        check!(
            cuModuleGetFunction(
                ptr::addr_of_mut!(fn_glob),
                mod_gt,
                c"add_global_bias".as_ptr()
            ),
            c"cuModuleGetFunction(&fn_glob, mod_gt, \"add_global_bias\")".as_ptr()
        );
        check!(
            cuModuleGetFunction(ptr::addr_of_mut!(fn_tex), mod_gt, c"sample_tex2d".as_ptr()),
            c"cuModuleGetFunction(&fn_tex, mod_gt, \"sample_tex2d\")".as_ptr()
        );
        let mut g_ptr: CUdeviceptr = 0;
        let mut g_bytes: usize = 0;
        check!(
            cuModuleGetGlobal(
                ptr::addr_of_mut!(g_ptr),
                ptr::addr_of_mut!(g_bytes),
                mod_gt,
                c"g_bias".as_ptr()
            ),
            c"cuModuleGetGlobal(&g_ptr, &g_bytes, mod_gt, \"g_bias\")".as_ptr()
        );
        let mut bias: u32 = 305397760;
        check!(
            cuMemcpyHtoD(
                g_ptr,
                ptr::addr_of_mut!(bias) as *const c_void,
                mem::size_of::<u32>()
            ),
            c"cuMemcpyHtoD(g_ptr, &bias, sizeof(bias))".as_ptr()
        );
        let mut d_gout: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_gout), 64 * mem::size_of::<u32>()),
            c"cuMemAlloc(&d_gout, 64 * sizeof(uint32_t))".as_ptr()
        );
        let mut g_params: [*mut c_void; 1] = [ptr::addr_of_mut!(d_gout) as *mut c_void];
        check!(
            cuLaunchKernel(
                fn_glob,
                1,
                1,
                1,
                64,
                1,
                1,
                0,
                ptr::null_mut(),
                ptr::addr_of_mut!(g_params) as *mut *mut c_void,
                ptr::null_mut()
            ),
            c"cuLaunchKernel(fn_glob, 1, 1, 1, 64, 1, 1, 0, NULL, g_params, NULL)".as_ptr()
        );
        let mut h_gout: [u32; 64] = [0; 64];
        check!(
            cuMemcpyDtoH(
                ptr::addr_of_mut!(h_gout) as *mut u32 as *mut c_void,
                d_gout,
                mem::size_of::<[u32; 64]>()
            ),
            c"cuMemcpyDtoH(h_gout, d_gout, sizeof(h_gout))".as_ptr()
        );
        global_sym_digest = 2166136261;
        global_sym_ok = (g_bytes == 4) as c_int;
        {
            let mut i: u32 = 0;
            while i < 64 {
                if h_gout[(i) as usize] != bias + i {
                    global_sym_ok = 0;
                }
                global_sym_digest ^= h_gout[(i) as usize];
                global_sym_digest = global_sym_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(cuMemFree(d_gout), c"cuMemFree(d_gout)".as_ptr());
        // 16x16 FP32 2D CUDA array + texture object
        let mut adesc: CUDA_ARRAY_DESCRIPTOR_LOCAL = mem::zeroed();
        memset(
            ptr::addr_of_mut!(adesc) as *mut c_void,
            0,
            mem::size_of::<CUDA_ARRAY_DESCRIPTOR_LOCAL>(),
        );
        adesc.Width = 16;
        adesc.Height = 16;
        adesc.Format = 32;
        // CU_AD_FORMAT_FLOAT
        adesc.NumChannels = 1;
        let mut arr: CUarray = ptr::null_mut();
        let ar: CUresult = cuArrayCreate(
            ptr::addr_of_mut!(arr),
            ptr::addr_of_mut!(adesc) as *const CUDA_ARRAY_DESCRIPTOR_LOCAL,
        );
        if (ar == 0) && (arr != ptr::null_mut()) {
            let mut h_tex_in: [f32; 256] = [0.0; 256];
            let mut h_tex_out: [f32; 256] = [0.0; 256];
            {
                let mut i: c_int = 0;
                while i < 256 {
                    h_tex_in[(i) as usize] = (i + 1) as f32 * 0.5f32;
                    h_tex_out[(i) as usize] = 0.0f32;
                    i += 1;
                }
            }
            let mut cp: CUDA_MEMCPY2D_LOCAL = mem::zeroed();
            memset(
                ptr::addr_of_mut!(cp) as *mut c_void,
                0,
                mem::size_of::<CUDA_MEMCPY2D_LOCAL>(),
            );
            cp.srcMemoryType = 1;
            // HOST
            cp.srcHost = ptr::addr_of_mut!(h_tex_in) as *mut f32 as *const c_void;
            cp.srcPitch = 16 * mem::size_of::<f32>();
            cp.dstMemoryType = 3;
            // ARRAY
            cp.dstArray = arr;
            cp.WidthInBytes = 16 * mem::size_of::<f32>();
            cp.Height = 16;
            check!(
                cuMemcpy2D(ptr::addr_of_mut!(cp) as *const CUDA_MEMCPY2D_LOCAL),
                c"cuMemcpy2D(&cp)".as_ptr()
            );
            let mut rdesc: CUDA_RESOURCE_DESC_LOCAL = mem::zeroed();
            memset(
                ptr::addr_of_mut!(rdesc) as *mut c_void,
                0,
                mem::size_of::<CUDA_RESOURCE_DESC_LOCAL>(),
            );
            rdesc.resType = 0;
            // CU_RESOURCE_TYPE_ARRAY
            rdesc.res.array.hArray = arr;
            let mut tdesc: CUDA_TEXTURE_DESC_LOCAL = mem::zeroed();
            memset(
                ptr::addr_of_mut!(tdesc) as *mut c_void,
                0,
                mem::size_of::<CUDA_TEXTURE_DESC_LOCAL>(),
            );
            tdesc.addressMode[0] = 1;
            // CLAMP
            tdesc.addressMode[1] = 1;
            tdesc.addressMode[2] = 1;
            tdesc.filterMode = 0;
            // POINT
            let mut tex: CUtexObject = 0;
            check!(
                cuTexObjectCreate(
                    ptr::addr_of_mut!(tex),
                    ptr::addr_of_mut!(rdesc) as *const CUDA_RESOURCE_DESC_LOCAL,
                    ptr::addr_of_mut!(tdesc) as *const CUDA_TEXTURE_DESC_LOCAL,
                    ptr::null()
                ),
                c"cuTexObjectCreate(&tex, &rdesc, &tdesc, NULL)".as_ptr()
            );
            let mut d_tout: CUdeviceptr = 0;
            check!(
                cuMemAlloc(ptr::addr_of_mut!(d_tout), mem::size_of::<[f32; 256]>()),
                c"cuMemAlloc(&d_tout, sizeof(h_tex_out))".as_ptr()
            );
            let mut t_params: [*mut c_void; 2] = [
                ptr::addr_of_mut!(tex) as *mut c_void,
                ptr::addr_of_mut!(d_tout) as *mut c_void,
            ];
            check!(
                cuLaunchKernel(
                    fn_tex,
                    1,
                    1,
                    1,
                    16,
                    16,
                    1,
                    0,
                    ptr::null_mut(),
                    ptr::addr_of_mut!(t_params) as *mut *mut c_void,
                    ptr::null_mut()
                ),
                c"cuLaunchKernel(fn_tex, 1, 1, 1, 16, 16, 1, 0, NULL, t_params, NULL)".as_ptr()
            );
            check!(
                cuMemcpyDtoH(
                    ptr::addr_of_mut!(h_tex_out) as *mut f32 as *mut c_void,
                    d_tout,
                    mem::size_of::<[f32; 256]>()
                ),
                c"cuMemcpyDtoH(h_tex_out, d_tout, sizeof(h_tex_out))".as_ptr()
            );
            tex2d_digest = 2166136261;
            tex2d_ok = 1;
            {
                let mut i: c_int = 0;
                while i < 256 {
                    if h_tex_out[(i) as usize] != h_tex_in[(i) as usize] {
                        tex2d_ok = 0;
                    }
                    let mut bits: u32 = 0;
                    memcpy(
                        ptr::addr_of_mut!(bits) as *mut c_void,
                        ptr::addr_of_mut!(h_tex_out[(i) as usize]) as *const c_void,
                        4,
                    );
                    tex2d_digest ^= bits;
                    tex2d_digest = tex2d_digest.wrapping_mul(16777619);
                    i += 1;
                }
            }
            check!(cuMemFree(d_tout), c"cuMemFree(d_tout)".as_ptr());
            check!(cuTexObjectDestroy(tex), c"cuTexObjectDestroy(tex)".as_ptr());
            check!(cuArrayDestroy(arr), c"cuArrayDestroy(arr)".as_ptr());
        } else {
            fprintf(
                stderr,
                c"cuArrayCreate_status=%d\n".as_ptr(),
                (ar) as CUresult,
            );
        }
        // 1z (v16): 8x8x4 3D CUDA Array + Surface Object (sust.b.3d + suld.b.3d)
        let mut fn_surf: CUfunction = ptr::null_mut();
        check!(
            cuModuleGetFunction(ptr::addr_of_mut!(fn_surf), mod_gt, c"rw_surf3d".as_ptr()),
            c"cuModuleGetFunction(&fn_surf, mod_gt, \"rw_surf3d\")".as_ptr()
        );
        let mut a3desc: CUDA_ARRAY3D_DESCRIPTOR_LOCAL = mem::zeroed();
        memset(
            ptr::addr_of_mut!(a3desc) as *mut c_void,
            0,
            mem::size_of::<CUDA_ARRAY3D_DESCRIPTOR_LOCAL>(),
        );
        a3desc.Width = 8;
        a3desc.Height = 8;
        a3desc.Depth = 4;
        a3desc.Format = 3;
        // CU_AD_FORMAT_UNSIGNED_INT32
        a3desc.NumChannels = 1;
        a3desc.Flags = 2;
        // CUDA_ARRAY3D_SURFACE_LDST
        let mut arr3: CUarray = ptr::null_mut();
        let a3r: CUresult = cuArray3DCreate(
            ptr::addr_of_mut!(arr3),
            ptr::addr_of_mut!(a3desc) as *const CUDA_ARRAY3D_DESCRIPTOR_LOCAL,
        );
        if (a3r == 0) && (arr3 != ptr::null_mut()) {
            let mut srdesc: CUDA_RESOURCE_DESC_LOCAL = mem::zeroed();
            memset(
                ptr::addr_of_mut!(srdesc) as *mut c_void,
                0,
                mem::size_of::<CUDA_RESOURCE_DESC_LOCAL>(),
            );
            srdesc.resType = 0;
            // CU_RESOURCE_TYPE_ARRAY
            srdesc.res.array.hArray = arr3;
            let mut surf: CUsurfObject = 0;
            check!(
                cuSurfObjectCreate(
                    ptr::addr_of_mut!(surf),
                    ptr::addr_of_mut!(srdesc) as *const CUDA_RESOURCE_DESC_LOCAL
                ),
                c"cuSurfObjectCreate(&surf, &srdesc)".as_ptr()
            );
            let mut d_sout: CUdeviceptr = 0;
            let mut h_sout: [u32; 256] = [0; 256];
            check!(
                cuMemAlloc(ptr::addr_of_mut!(d_sout), mem::size_of::<[u32; 256]>()),
                c"cuMemAlloc(&d_sout, sizeof(h_sout))".as_ptr()
            );
            let mut s_params: [*mut c_void; 2] = [
                ptr::addr_of_mut!(surf) as *mut c_void,
                ptr::addr_of_mut!(d_sout) as *mut c_void,
            ];
            check!(
                cuLaunchKernel(
                    fn_surf,
                    1,
                    1,
                    1,
                    8,
                    8,
                    4,
                    0,
                    ptr::null_mut(),
                    ptr::addr_of_mut!(s_params) as *mut *mut c_void,
                    ptr::null_mut()
                ),
                c"cuLaunchKernel(fn_surf, 1, 1, 1, 8, 8, 4, 0, NULL, s_params, NULL)".as_ptr()
            );
            check!(
                cuMemcpyDtoH(
                    ptr::addr_of_mut!(h_sout) as *mut u32 as *mut c_void,
                    d_sout,
                    mem::size_of::<[u32; 256]>()
                ),
                c"cuMemcpyDtoH(h_sout, d_sout, sizeof(h_sout))".as_ptr()
            );
            surf3d_digest = 2166136261;
            surf3d_ok = 1;
            {
                let mut i: u32 = 0;
                while i < 256 {
                    if h_sout[(i) as usize] != i + 100 {
                        surf3d_ok = 0;
                    }
                    surf3d_digest ^= h_sout[(i) as usize];
                    surf3d_digest = surf3d_digest.wrapping_mul(16777619);
                    i += 1;
                }
            }
            check!(cuMemFree(d_sout), c"cuMemFree(d_sout)".as_ptr());
            check!(
                cuSurfObjectDestroy(surf),
                c"cuSurfObjectDestroy(surf)".as_ptr()
            );
            check!(cuArrayDestroy(arr3), c"cuArrayDestroy(arr3)".as_ptr());
        } else {
            fprintf(
                stderr,
                c"cuArray3DCreate_status=%d\n".as_ptr(),
                (a3r) as CUresult,
            );
        }
        check!(cuModuleUnload(mod_gt), c"cuModuleUnload(mod_gt)".as_ptr());
    }
    // 1aa (v16): Stream Memory Operations (cuStreamWriteValue32 + cuStreamWaitValue32)
    let mut stream_memop_ok: c_int = 0;
    {
        let mut s_wr: CUstream = ptr::null_mut();
        let mut s_rd: CUstream = ptr::null_mut();
        check!(
            cuStreamCreate(ptr::addr_of_mut!(s_wr), 0),
            c"cuStreamCreate(&s_wr, 0)".as_ptr()
        );
        check!(
            cuStreamCreate(ptr::addr_of_mut!(s_rd), 0),
            c"cuStreamCreate(&s_rd, 0)".as_ptr()
        );
        let mut d_sem: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_sem), 4096),
            c"cuMemAlloc(&d_sem, 4096)".as_ptr()
        );
        check!(
            cuMemsetD32(d_sem, 0, 1024),
            c"cuMemsetD32(d_sem, 0, 1024)".as_ptr()
        );
        check!(
            cuStreamWriteValue32(s_wr, d_sem, 3405648436, 0),
            c"cuStreamWriteValue32(s_wr, d_sem, 0xCAFE1234u, 0)".as_ptr()
        );
        check!(
            cuStreamWaitValue32(s_rd, d_sem, 3405648436, 2),
            c"cuStreamWaitValue32(s_rd, d_sem, 0xCAFE1234u, 2 )".as_ptr()
        );
        // CU_STREAM_WAIT_VALUE_EQ
        check!(
            cuStreamSynchronize(s_rd),
            c"cuStreamSynchronize(s_rd)".as_ptr()
        );
        check!(
            cuStreamSynchronize(s_wr),
            c"cuStreamSynchronize(s_wr)".as_ptr()
        );
        let mut sv: u32 = 0;
        check!(
            cuMemcpyDtoH(
                ptr::addr_of_mut!(sv) as *mut c_void,
                d_sem,
                mem::size_of::<u32>()
            ),
            c"cuMemcpyDtoH(&sv, d_sem, sizeof(sv))".as_ptr()
        );
        stream_memop_ok = (sv == 3405648436) as c_int;
        check!(cuMemFree(d_sem), c"cuMemFree(d_sem)".as_ptr());
        check!(cuStreamDestroy(s_rd), c"cuStreamDestroy(s_rd)".as_ptr());
        check!(cuStreamDestroy(s_wr), c"cuStreamDestroy(s_wr)".as_ptr());
    }
    // 1ab (v17): CUDA Graph MemsetNode -> MemcpyNode (D2D) -> MemcpyNode (D2H)
    let mut graph_mem_ok: c_int = 0;
    let mut graph_mem_digest: u32 = 0;
    {
        let mut d_ga: CUdeviceptr = 0;
        let mut d_gb: CUdeviceptr = 0;
        let mut h_gout: [u32; 256] = [0; 256];
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_ga), 1024),
            c"cuMemAlloc(&d_ga, 1024)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_gb), 1024),
            c"cuMemAlloc(&d_gb, 1024)".as_ptr()
        );
        let mut gm: CUgraph = ptr::null_mut();
        let mut n_set: CUgraphNode = ptr::null_mut();
        let mut n_d2d: CUgraphNode = ptr::null_mut();
        let mut n_d2h: CUgraphNode = ptr::null_mut();
        check!(
            cuGraphCreate(ptr::addr_of_mut!(gm), 0),
            c"cuGraphCreate(&gm, 0)".as_ptr()
        );
        let mut mp: CUDA_MEMSET_NODE_PARAMS_LOCAL = mem::zeroed();
        memset(
            ptr::addr_of_mut!(mp) as *mut c_void,
            0,
            mem::size_of::<CUDA_MEMSET_NODE_PARAMS_LOCAL>(),
        );
        mp.dst = d_ga;
        mp.value = 287454020;
        mp.elementSize = 4;
        mp.width = 256;
        mp.height = 1;
        check!(
            cuGraphAddMemsetNode(
                ptr::addr_of_mut!(n_set),
                gm,
                ptr::null(),
                0,
                ptr::addr_of_mut!(mp) as *const CUDA_MEMSET_NODE_PARAMS_LOCAL,
                ctx
            ),
            c"cuGraphAddMemsetNode(&n_set, gm, NULL, 0, &mp, ctx)".as_ptr()
        );
        let mut cp1: CUDA_MEMCPY3D_LOCAL = mem::zeroed();
        let mut cp2: CUDA_MEMCPY3D_LOCAL = mem::zeroed();
        memset(
            ptr::addr_of_mut!(cp1) as *mut c_void,
            0,
            mem::size_of::<CUDA_MEMCPY3D_LOCAL>(),
        );
        cp1.srcMemoryType = 2;
        cp1.srcDevice = d_ga;
        cp1.dstMemoryType = 2;
        cp1.dstDevice = d_gb;
        cp1.WidthInBytes = 1024;
        cp1.Height = 1;
        cp1.Depth = 1;
        check!(
            cuGraphAddMemcpyNode(
                ptr::addr_of_mut!(n_d2d),
                gm,
                ptr::addr_of_mut!(n_set) as *const CUgraphNode,
                1,
                ptr::addr_of_mut!(cp1) as *const CUDA_MEMCPY3D_LOCAL,
                ctx
            ),
            c"cuGraphAddMemcpyNode(&n_d2d, gm, &n_set, 1, &cp1, ctx)".as_ptr()
        );
        memset(
            ptr::addr_of_mut!(cp2) as *mut c_void,
            0,
            mem::size_of::<CUDA_MEMCPY3D_LOCAL>(),
        );
        cp2.srcMemoryType = 2;
        cp2.srcDevice = d_gb;
        cp2.dstMemoryType = 1;
        cp2.dstHost = ptr::addr_of_mut!(h_gout) as *mut u32 as *mut c_void;
        cp2.WidthInBytes = 1024;
        cp2.Height = 1;
        cp2.Depth = 1;
        check!(
            cuGraphAddMemcpyNode(
                ptr::addr_of_mut!(n_d2h),
                gm,
                ptr::addr_of_mut!(n_d2d) as *const CUgraphNode,
                1,
                ptr::addr_of_mut!(cp2) as *const CUDA_MEMCPY3D_LOCAL,
                ctx
            ),
            c"cuGraphAddMemcpyNode(&n_d2h, gm, &n_d2d, 1, &cp2, ctx)".as_ptr()
        );
        let mut gme: CUgraphExec = ptr::null_mut();
        check!(
            cuGraphInstantiateWithFlags(ptr::addr_of_mut!(gme), gm, 0),
            c"cuGraphInstantiateWithFlags(&gme, gm, 0)".as_ptr()
        );
        check!(
            cuGraphLaunch(gme, stream),
            c"cuGraphLaunch(gme, stream)".as_ptr()
        );
        check!(
            cuStreamSynchronize(stream),
            c"cuStreamSynchronize(stream)".as_ptr()
        );
        graph_mem_digest = 2166136261;
        graph_mem_ok = 1;
        {
            let mut i: c_int = 0;
            while i < 256 {
                if h_gout[(i) as usize] != 287454020 {
                    graph_mem_ok = 0;
                }
                graph_mem_digest ^= h_gout[(i) as usize];
                graph_mem_digest = graph_mem_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(cuGraphExecDestroy(gme), c"cuGraphExecDestroy(gme)".as_ptr());
        check!(cuGraphDestroy(gm), c"cuGraphDestroy(gm)".as_ptr());
        check!(cuMemFree(d_gb), c"cuMemFree(d_gb)".as_ptr());
        check!(cuMemFree(d_ga), c"cuMemFree(d_ga)".as_ptr());
    }
    // 1ac (v17+v18): Concurrent Multi-Process CUDA + CUDA IPC Memory & Event Handles
    let mut mp_ipc_ok: c_int = 0;
    let mut ipc_event_ok: c_int = 0;
    let mut ipc_unsupported: c_int = 0;
    if ipc_pid > 0 {
        let mut d_ipc: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_ipc), 4096),
            c"cuMemAlloc(&d_ipc, 4096)".as_ptr()
        );
        let mut ipc_ev: CUevent = ptr::null_mut();
        check!(
            cuEventCreate(ptr::addr_of_mut!(ipc_ev), (2 | 4) as c_uint),
            c"cuEventCreate(&ipc_ev, 0x2 | 0x4 )".as_ptr()
        );
        // DISABLE_TIMING | INTERPROCESS
        check!(
            cuMemsetD32(d_ipc, 1111621632, 1024),
            c"cuMemsetD32(d_ipc, 0x42420000u, 1024)".as_ptr()
        );
        check!(
            cuEventRecord(ipc_ev, stream),
            c"cuEventRecord(ipc_ev, stream)".as_ptr()
        );
        check!(
            cuStreamSynchronize(stream),
            c"cuStreamSynchronize(stream)".as_ptr()
        );
        let mut hbytes: [u8; 128] = [0; 128];
        memset(
            ptr::addr_of_mut!(hbytes) as *mut u8 as *mut c_void,
            0,
            mem::size_of::<[u8; 128]>(),
        );
        let ir: CUresult = cuIpcGetMemHandle(ptr::addr_of_mut!(hbytes) as *mut u8, d_ipc);
        let er: CUresult = cuIpcGetEventHandle(
            (ptr::addr_of_mut!(hbytes) as *mut u8).offset((64) as isize),
            ipc_ev,
        );
        if (ir == 0) && (er == 0) {
            if write(
                send_to_peer,
                ptr::addr_of_mut!(hbytes) as *mut u8 as *const c_void,
                128,
            ) == 128
            {
                let mut child_st: u8 = 1;
                if (read(
                    receive_from_peer,
                    ptr::addr_of_mut!(child_st) as *mut c_void,
                    1,
                ) == 1)
                    && ((child_st as c_int == 0) || (child_st as c_int == 2))
                {
                    let mut v: u32 = 0;
                    check!(
                        cuMemcpyDtoH(
                            ptr::addr_of_mut!(v) as *mut c_void,
                            d_ipc,
                            mem::size_of::<u32>()
                        ),
                        c"cuMemcpyDtoH(&v, d_ipc, sizeof(v))".as_ptr()
                    );
                    mp_ipc_ok = (v == 3203364727) as c_int;
                    ipc_event_ok = (child_st as c_int == 0) as c_int;
                }
            }
        } else if ((is_integrated != 0) && ((ir == 0) || (ir == 801))) && ((er == 0) || (er == 801))
        {
            ipc_unsupported = 1;
            fprintf(
                stderr,
                c"cuIpcGetHandle_unsupported_on_integrated_gpu mem=%d ev=%d\n".as_ptr(),
                (ir) as CUresult,
                (er) as CUresult,
            );
        } else {
            fprintf(
                stderr,
                c"cuIpcGetHandle_status mem=%d ev=%d\n".as_ptr(),
                (ir) as CUresult,
                (er) as CUresult,
            );
        }
        close(send_to_peer);
        close(receive_from_peer);
        let mut st: c_int = 0;
        waitpid(ipc_pid, ptr::addr_of_mut!(st), 0);
        check!(cuEventDestroy(ipc_ev), c"cuEventDestroy(ipc_ev)".as_ptr());
        check!(cuMemFree(d_ipc), c"cuMemFree(d_ipc)".as_ptr());
    }
    // 1ad (v18): CUDA Graph Child Graph Node (cuGraphAddChildGraphNode)
    let mut graph_child_ok: c_int = 0;
    let mut graph_child_digest: u32 = 0;
    {
        let mut d_ca: CUdeviceptr = 0;
        let mut d_cb: CUdeviceptr = 0;
        let mut h_cout: [u32; 128] = [0; 128];
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_ca), 512),
            c"cuMemAlloc(&d_ca, 512)".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_cb), 512),
            c"cuMemAlloc(&d_cb, 512)".as_ptr()
        );
        let mut child_g: CUgraph = ptr::null_mut();
        let mut parent_g: CUgraph = ptr::null_mut();
        let mut cn_set: CUgraphNode = ptr::null_mut();
        let mut cn_d2d: CUgraphNode = ptr::null_mut();
        let mut pn_child: CUgraphNode = ptr::null_mut();
        let mut pn_d2h: CUgraphNode = ptr::null_mut();
        check!(
            cuGraphCreate(ptr::addr_of_mut!(child_g), 0),
            c"cuGraphCreate(&child_g, 0)".as_ptr()
        );
        let mut cmp: CUDA_MEMSET_NODE_PARAMS_LOCAL = mem::zeroed();
        memset(
            ptr::addr_of_mut!(cmp) as *mut c_void,
            0,
            mem::size_of::<CUDA_MEMSET_NODE_PARAMS_LOCAL>(),
        );
        cmp.dst = d_ca;
        cmp.value = 1432778632;
        cmp.elementSize = 4;
        cmp.width = 128;
        cmp.height = 1;
        check!(
            cuGraphAddMemsetNode(
                ptr::addr_of_mut!(cn_set),
                child_g,
                ptr::null(),
                0,
                ptr::addr_of_mut!(cmp) as *const CUDA_MEMSET_NODE_PARAMS_LOCAL,
                ctx
            ),
            c"cuGraphAddMemsetNode(&cn_set, child_g, NULL, 0, &cmp, ctx)".as_ptr()
        );
        let mut ccp1: CUDA_MEMCPY3D_LOCAL = mem::zeroed();
        let mut ccp2: CUDA_MEMCPY3D_LOCAL = mem::zeroed();
        memset(
            ptr::addr_of_mut!(ccp1) as *mut c_void,
            0,
            mem::size_of::<CUDA_MEMCPY3D_LOCAL>(),
        );
        ccp1.srcMemoryType = 2;
        ccp1.srcDevice = d_ca;
        ccp1.dstMemoryType = 2;
        ccp1.dstDevice = d_cb;
        ccp1.WidthInBytes = 512;
        ccp1.Height = 1;
        ccp1.Depth = 1;
        check!(
            cuGraphAddMemcpyNode(
                ptr::addr_of_mut!(cn_d2d),
                child_g,
                ptr::addr_of_mut!(cn_set) as *const CUgraphNode,
                1,
                ptr::addr_of_mut!(ccp1) as *const CUDA_MEMCPY3D_LOCAL,
                ctx
            ),
            c"cuGraphAddMemcpyNode(&cn_d2d, child_g, &cn_set, 1, &ccp1, ctx)".as_ptr()
        );
        check!(
            cuGraphCreate(ptr::addr_of_mut!(parent_g), 0),
            c"cuGraphCreate(&parent_g, 0)".as_ptr()
        );
        check!(
            cuGraphAddChildGraphNode(
                ptr::addr_of_mut!(pn_child),
                parent_g,
                ptr::null(),
                0,
                child_g
            ),
            c"cuGraphAddChildGraphNode(&pn_child, parent_g, NULL, 0, child_g)".as_ptr()
        );
        memset(
            ptr::addr_of_mut!(ccp2) as *mut c_void,
            0,
            mem::size_of::<CUDA_MEMCPY3D_LOCAL>(),
        );
        ccp2.srcMemoryType = 2;
        ccp2.srcDevice = d_cb;
        ccp2.dstMemoryType = 1;
        ccp2.dstHost = ptr::addr_of_mut!(h_cout) as *mut u32 as *mut c_void;
        ccp2.WidthInBytes = 512;
        ccp2.Height = 1;
        ccp2.Depth = 1;
        check!(
            cuGraphAddMemcpyNode(
                ptr::addr_of_mut!(pn_d2h),
                parent_g,
                ptr::addr_of_mut!(pn_child) as *const CUgraphNode,
                1,
                ptr::addr_of_mut!(ccp2) as *const CUDA_MEMCPY3D_LOCAL,
                ctx
            ),
            c"cuGraphAddMemcpyNode(&pn_d2h, parent_g, &pn_child, 1, &ccp2, ctx)".as_ptr()
        );
        let mut pge: CUgraphExec = ptr::null_mut();
        check!(
            cuGraphInstantiateWithFlags(ptr::addr_of_mut!(pge), parent_g, 0),
            c"cuGraphInstantiateWithFlags(&pge, parent_g, 0)".as_ptr()
        );
        check!(
            cuGraphLaunch(pge, stream),
            c"cuGraphLaunch(pge, stream)".as_ptr()
        );
        check!(
            cuStreamSynchronize(stream),
            c"cuStreamSynchronize(stream)".as_ptr()
        );
        graph_child_digest = 2166136261;
        graph_child_ok = 1;
        {
            let mut i: c_int = 0;
            while i < 128 {
                if h_cout[(i) as usize] != 1432778632 {
                    graph_child_ok = 0;
                }
                graph_child_digest ^= h_cout[(i) as usize];
                graph_child_digest = graph_child_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(cuGraphExecDestroy(pge), c"cuGraphExecDestroy(pge)".as_ptr());
        check!(
            cuGraphDestroy(parent_g),
            c"cuGraphDestroy(parent_g)".as_ptr()
        );
        check!(cuGraphDestroy(child_g), c"cuGraphDestroy(child_g)".as_ptr());
        check!(cuMemFree(d_cb), c"cuMemFree(d_cb)".as_ptr());
        check!(cuMemFree(d_ca), c"cuMemFree(d_ca)".as_ptr());
    }
    // 1ae (v18): Concurrent Multi-Context Switching in One Process
    let mut multi_ctx_ok: c_int = 0;
    let mut multi_ctx_digest: u32 = 0;
    {
        let mut d_a: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_a), 4096),
            c"cuMemAlloc(&d_a, 4096)".as_ptr()
        );
        check!(
            cuMemsetD32(d_a, 2863272209, 1024),
            c"cuMemsetD32(d_a, 0xAAAA1111u, 1024)".as_ptr()
        );
        let mut ctx_b: CUcontext = ptr::null_mut();
        check!(
            cuCtxCreate(ptr::addr_of_mut!(ctx_b), 0, dev),
            c"cuCtxCreate(&ctx_b, 0, dev)".as_ptr()
        );
        let mut d_b: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_b), 4096),
            c"cuMemAlloc(&d_b, 4096)".as_ptr()
        );
        check!(
            cuMemsetD32(d_b, 3149603362, 1024),
            c"cuMemsetD32(d_b, 0xBBBB2222u, 1024)".as_ptr()
        );
        let mut wb: u32 = 0;
        let mut wa: u32 = 0;
        check!(
            cuMemcpyDtoH(ptr::addr_of_mut!(wb) as *mut c_void, d_b, 4),
            c"cuMemcpyDtoH(&wb, d_b, 4)".as_ptr()
        );
        check!(cuCtxSetCurrent(ctx), c"cuCtxSetCurrent(ctx)".as_ptr());
        check!(
            cuMemcpyDtoH(ptr::addr_of_mut!(wa) as *mut c_void, d_a, 4),
            c"cuMemcpyDtoH(&wa, d_a, 4)".as_ptr()
        );
        check!(cuCtxSetCurrent(ctx_b), c"cuCtxSetCurrent(ctx_b)".as_ptr());
        check!(cuMemFree(d_b), c"cuMemFree(d_b)".as_ptr());
        check!(cuCtxDestroy(ctx_b), c"cuCtxDestroy(ctx_b)".as_ptr());
        check!(cuCtxSetCurrent(ctx), c"cuCtxSetCurrent(ctx)".as_ptr());
        check!(cuMemFree(d_a), c"cuMemFree(d_a)".as_ptr());
        multi_ctx_ok = ((wa == 2863272209) && (wb == 3149603362)) as c_int;
        multi_ctx_digest = wa ^ wb * 16777619;
    }
    // 1af (v19): Real unmodified NVRTC (runtime CUDA C++ -> PTX -> active SM execution)
    let mut nvrtc_ok: c_int = 0;
    let mut nvrtc_digest: u32 = 0;
    let mut nvrtc_from_so13 = false;
    let mut nvrtc: *mut c_void = dlopen(c"libnvrtc.so.11.2".as_ptr(), RTLD_NOW);
    if nvrtc.is_null() {
        nvrtc = dlopen(c"libnvrtc.so.12".as_ptr(), RTLD_NOW);
    }
    if nvrtc.is_null() {
        nvrtc = dlopen(c"libnvrtc.so.13".as_ptr(), RTLD_NOW);
        nvrtc_from_so13 = !nvrtc.is_null();
    }
    if !nvrtc.is_null() {
        let nvrtcCreateProgram: unsafe extern "C" fn(
            *mut nvrtcProgram,
            *const c_char,
            *const c_char,
            c_int,
            *const *const c_char,
            *const *const c_char,
        ) -> c_int = load_symbol(nvrtc, c"nvrtcCreateProgram".as_ptr());
        let nvrtcCompileProgram: unsafe extern "C" fn(
            nvrtcProgram,
            c_int,
            *const *const c_char,
        ) -> c_int = load_symbol(nvrtc, c"nvrtcCompileProgram".as_ptr());
        let nvrtcGetPTXSize: unsafe extern "C" fn(nvrtcProgram, *mut usize) -> c_int =
            load_symbol(nvrtc, c"nvrtcGetPTXSize".as_ptr());
        let nvrtcGetPTX: unsafe extern "C" fn(nvrtcProgram, *mut c_char) -> c_int =
            load_symbol(nvrtc, c"nvrtcGetPTX".as_ptr());
        let nvrtcDestroyProgram: unsafe extern "C" fn(*mut nvrtcProgram) -> c_int =
            load_symbol(nvrtc, c"nvrtcDestroyProgram".as_ptr());
        let src: *const c_char = c"extern \"C\" __global__ void saxpy_k(float a, const float *x, float *y, int n) {\n  int i = blockIdx.x * blockDim.x + threadIdx.x;\n  if (i < n) y[i] = a * x[i] + y[i];\n}\n".as_ptr();
        let mut prog: nvrtcProgram = ptr::null_mut();
        let cuda_arch: *const c_char = (getenv(c"NV_RS_CUDA_ARCH".as_ptr())) as *const c_char;
        let mut arch_opt: [c_char; 64] = [0; 64];
        let mut device_arch: [c_char; 24] = [0; 24];
        if cc_major < 7 {
            snprintf(device_arch.as_mut_ptr(), device_arch.len(), c"compute_%d%d".as_ptr(), cc_major, cc_minor);
        } else {
            device_arch[..11].copy_from_slice(if nvrtc_from_so13 { b"compute_75\0" } else { b"compute_70\0" }.map(|byte| byte as c_char).as_slice());
        }
        snprintf(
            ptr::addr_of_mut!(arch_opt) as *mut c_char,
            mem::size_of::<[c_char; 64]>(),
            c"--gpu-architecture=%s".as_ptr(),
            if (!cuda_arch.is_null()) && ((*(cuda_arch)) as c_int != 0) {
                cuda_arch
            } else {
                device_arch.as_ptr()
            },
        );
        let mut opts: [*const c_char; 1] =
            [ptr::addr_of_mut!(arch_opt) as *mut c_char as *const c_char];
        let mut ptx: *mut c_char = ptr::null_mut();
        let mut nmod: CUmodule = ptr::null_mut();
        let mut nfn: CUfunction = ptr::null_mut();
        'nvrtc_setup: {
        let mut nr = nvrtcCreateProgram(
                ptr::addr_of_mut!(prog),
                src,
                c"saxpy.cu".as_ptr(),
                0,
                ptr::null(),
                ptr::null()
            );
        if nr != 0 { fprintf(stderr, c"FAIL nvrtcCreateProgram: status=%d\n".as_ptr(), nr); break 'nvrtc_setup; }
        nr = nvrtcCompileProgram(
                prog,
                1,
                ptr::addr_of_mut!(opts) as *mut *const c_char as *const *const c_char
            );
        if nr != 0 { fprintf(stderr, c"FAIL nvrtcCompileProgram: status=%d\n".as_ptr(), nr); break 'nvrtc_setup; }
        let mut ptx_sz: usize = 0;
        nr = nvrtcGetPTXSize(prog, ptr::addr_of_mut!(ptx_sz));
        if nr != 0 { fprintf(stderr, c"FAIL nvrtcGetPTXSize: status=%d\n".as_ptr(), nr); break 'nvrtc_setup; }
        ptx = must_malloc(ptx_sz + 1).cast();
        nr = nvrtcGetPTX(prog, ptx);
        if nr != 0 { fprintf(stderr, c"FAIL nvrtcGetPTX: status=%d\n".as_ptr(), nr); break 'nvrtc_setup; }
        *(ptx).add(ptx_sz) = 0 as c_char;
        check!(
            nvrtcDestroyProgram(ptr::addr_of_mut!(prog)),
            c"nvrtcDestroyProgram(&prog)".as_ptr()
        );
        prog = ptr::null_mut();
        nr = cuModuleLoadData(ptr::addr_of_mut!(nmod), ptx as *const c_void);
        if nr != 0 { fprintf(stderr, c"FAIL cuModuleLoadData: status=%d\n".as_ptr(), nr); break 'nvrtc_setup; }
        free(ptx as *mut c_void);
        ptx = ptr::null_mut();
        check!(
            cuModuleGetFunction(ptr::addr_of_mut!(nfn), nmod, c"saxpy_k".as_ptr()),
            c"cuModuleGetFunction(&nfn, nmod, \"saxpy_k\")".as_ptr()
        );
        let NN: c_int = 1024;
        let mut hx: [f32; 1024] = [0.0; 1024];
        let mut hy: [f32; 1024] = [0.0; 1024];
        {
            let mut i: c_int = 0;
            while i < NN {
                hx[(i) as usize] = (i + 1) as f32;
                hy[(i) as usize] = 0.5f32 * i as f32;
                i += 1;
            }
        }
        let mut dx: CUdeviceptr = 0;
        let mut dy: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dx), mem::size_of::<[f32; 1024]>()),
            c"cuMemAlloc(&dx, sizeof(hx))".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dy), mem::size_of::<[f32; 1024]>()),
            c"cuMemAlloc(&dy, sizeof(hy))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                dx,
                ptr::addr_of_mut!(hx) as *mut f32 as *const c_void,
                mem::size_of::<[f32; 1024]>()
            ),
            c"cuMemcpyHtoD(dx, hx, sizeof(hx))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                dy,
                ptr::addr_of_mut!(hy) as *mut f32 as *const c_void,
                mem::size_of::<[f32; 1024]>()
            ),
            c"cuMemcpyHtoD(dy, hy, sizeof(hy))".as_ptr()
        );
        let mut alpha: f32 = 2.5f32;
        let mut nn: c_int = NN;
        let mut kargs: [*mut c_void; 4] = [
            ptr::addr_of_mut!(alpha) as *mut c_void,
            ptr::addr_of_mut!(dx) as *mut c_void,
            ptr::addr_of_mut!(dy) as *mut c_void,
            ptr::addr_of_mut!(nn) as *mut c_void,
        ];
        check!(
            cuLaunchKernel(
                nfn,
                4,
                1,
                1,
                256,
                1,
                1,
                0,
                stream,
                ptr::addr_of_mut!(kargs) as *mut *mut c_void,
                ptr::null_mut()
            ),
            c"cuLaunchKernel(nfn, 4, 1, 1, 256, 1, 1, 0, stream, kargs, NULL)".as_ptr()
        );
        check!(
            cuStreamSynchronize(stream),
            c"cuStreamSynchronize(stream)".as_ptr()
        );
        check!(
            cuMemcpyDtoH(
                ptr::addr_of_mut!(hy) as *mut f32 as *mut c_void,
                dy,
                mem::size_of::<[f32; 1024]>()
            ),
            c"cuMemcpyDtoH(hy, dy, sizeof(hy))".as_ptr()
        );
        nvrtc_digest = 2166136261;
        nvrtc_ok = 1;
        {
            let mut i: c_int = 0;
            while i < NN {
                let exp: f32 = 2.5f32 * (i + 1) as f32 + 0.5f32 * i as f32;
                if hy[(i) as usize] != exp {
                    nvrtc_ok = 0;
                }
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(hy[(i) as usize]) as *const c_void,
                    4,
                );
                nvrtc_digest ^= bits;
                nvrtc_digest = nvrtc_digest.wrapping_mul(16777619);
                i += 1;
            }
        }
        check!(cuMemFree(dy), c"cuMemFree(dy)".as_ptr());
        check!(cuMemFree(dx), c"cuMemFree(dx)".as_ptr());
        check!(cuModuleUnload(nmod), c"cuModuleUnload(nmod)".as_ptr());
        }
        if !prog.is_null() { let _ = nvrtcDestroyProgram(ptr::addr_of_mut!(prog)); }
        free(ptx.cast());
    }
    // 1ag (v19): Real unmodified libcusparse.so.11 (64x64 CSR tridiagonal SpMV)
    let mut cusparse_ok: c_int = 0;
    let mut cusparse_digest: u32 = 0;
    let mut cusparse: *mut c_void = dlopen(c"libcusparse.so.11".as_ptr(), RTLD_NOW);
    if cusparse.is_null() {
        cusparse = dlopen(c"libcusparse.so.12".as_ptr(), RTLD_NOW);
    }
    if !cusparse.is_null() {
        let cusparseCreate: unsafe extern "C" fn(*mut cusparseHandle_t) -> c_int =
            load_symbol(cusparse, c"cusparseCreate".as_ptr());
        let cusparseDestroy: unsafe extern "C" fn(cusparseHandle_t) -> c_int =
            load_symbol(cusparse, c"cusparseDestroy".as_ptr());
        let cusparseCreateCsr: unsafe extern "C" fn(
            *mut cusparseSpMatDescr_t,
            i64,
            i64,
            i64,
            *mut c_void,
            *mut c_void,
            *mut c_void,
            c_int,
            c_int,
            c_int,
            c_int,
        ) -> c_int = load_symbol(cusparse, c"cusparseCreateCsr".as_ptr());
        let cusparseDestroySpMat: unsafe extern "C" fn(cusparseSpMatDescr_t) -> c_int =
            load_symbol(cusparse, c"cusparseDestroySpMat".as_ptr());
        let cusparseCreateDnVec: unsafe extern "C" fn(
            *mut cusparseDnVecDescr_t,
            i64,
            *mut c_void,
            c_int,
        ) -> c_int = load_symbol(cusparse, c"cusparseCreateDnVec".as_ptr());
        let cusparseDestroyDnVec: unsafe extern "C" fn(cusparseDnVecDescr_t) -> c_int =
            load_symbol(cusparse, c"cusparseDestroyDnVec".as_ptr());
        let cusparseSpMV_bufferSize: unsafe extern "C" fn(
            cusparseHandle_t,
            c_int,
            *const c_void,
            cusparseSpMatDescr_t,
            cusparseDnVecDescr_t,
            *const c_void,
            cusparseDnVecDescr_t,
            c_int,
            c_int,
            *mut usize,
        ) -> c_int = load_symbol(cusparse, c"cusparseSpMV_bufferSize".as_ptr());
        let cusparseSpMV: unsafe extern "C" fn(
            cusparseHandle_t,
            c_int,
            *const c_void,
            cusparseSpMatDescr_t,
            cusparseDnVecDescr_t,
            *const c_void,
            cusparseDnVecDescr_t,
            c_int,
            c_int,
            *mut c_void,
        ) -> c_int = load_symbol(cusparse, c"cusparseSpMV".as_ptr());
        let SN: c_int = 64;
        let mut h_row: [c_int; 65] = [0; 65];
        let mut h_col: [c_int; 192] = [0; 192];
        let mut h_val: [f32; 192] = [0.0; 192];
        let mut h_x: [f32; 64] = [0.0; 64];
        let mut h_y: [f32; 64] = [0.0; 64];
        let mut nnz: c_int = 0;
        {
            let mut r: c_int = 0;
            while r < SN {
                h_row[(r) as usize] = nnz;
                h_x[(r) as usize] = (r + 1) as f32;
                h_y[(r) as usize] = 0.0f32;
                if r > 0 {
                    h_col[(nnz) as usize] = r - 1;
                    h_val[(nnz) as usize] = -1.0f32;
                    nnz += 1;
                }
                h_col[(nnz) as usize] = r;
                h_val[(nnz) as usize] = 4.0f32;
                nnz += 1;
                if r + 1 < SN {
                    h_col[(nnz) as usize] = r + 1;
                    h_val[(nnz) as usize] = -1.0f32;
                    nnz += 1;
                }
                r += 1;
            }
        }
        h_row[(SN) as usize] = nnz;
        let mut d_row: CUdeviceptr = 0;
        let mut d_col: CUdeviceptr = 0;
        let mut d_val: CUdeviceptr = 0;
        let mut d_sx: CUdeviceptr = 0;
        let mut d_sy: CUdeviceptr = 0;
        let mut d_ws: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_row), mem::size_of::<[c_int; 65]>()),
            c"cuMemAlloc(&d_row, sizeof(h_row))".as_ptr()
        );
        check!(
            cuMemAlloc(
                ptr::addr_of_mut!(d_col),
                nnz as usize * mem::size_of::<c_int>()
            ),
            c"cuMemAlloc(&d_col, (size_t)nnz * sizeof(int))".as_ptr()
        );
        check!(
            cuMemAlloc(
                ptr::addr_of_mut!(d_val),
                nnz as usize * mem::size_of::<f32>()
            ),
            c"cuMemAlloc(&d_val, (size_t)nnz * sizeof(float))".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_sx), mem::size_of::<[f32; 64]>()),
            c"cuMemAlloc(&d_sx, sizeof(h_x))".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(d_sy), mem::size_of::<[f32; 64]>()),
            c"cuMemAlloc(&d_sy, sizeof(h_y))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                d_row,
                ptr::addr_of_mut!(h_row) as *mut c_int as *const c_void,
                mem::size_of::<[c_int; 65]>()
            ),
            c"cuMemcpyHtoD(d_row, h_row, sizeof(h_row))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                d_col,
                ptr::addr_of_mut!(h_col) as *mut c_int as *const c_void,
                nnz as usize * mem::size_of::<c_int>()
            ),
            c"cuMemcpyHtoD(d_col, h_col, (size_t)nnz * sizeof(int))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                d_val,
                ptr::addr_of_mut!(h_val) as *mut f32 as *const c_void,
                nnz as usize * mem::size_of::<f32>()
            ),
            c"cuMemcpyHtoD(d_val, h_val, (size_t)nnz * sizeof(float))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                d_sx,
                ptr::addr_of_mut!(h_x) as *mut f32 as *const c_void,
                mem::size_of::<[f32; 64]>()
            ),
            c"cuMemcpyHtoD(d_sx, h_x, sizeof(h_x))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                d_sy,
                ptr::addr_of_mut!(h_y) as *mut f32 as *const c_void,
                mem::size_of::<[f32; 64]>()
            ),
            c"cuMemcpyHtoD(d_sy, h_y, sizeof(h_y))".as_ptr()
        );
        let mut sh: cusparseHandle_t = ptr::null_mut();
        let mut matA: cusparseSpMatDescr_t = ptr::null_mut();
        let mut vecX: cusparseDnVecDescr_t = ptr::null_mut();
        let mut vecY: cusparseDnVecDescr_t = ptr::null_mut();
        check!(
            cusparseCreate(ptr::addr_of_mut!(sh)),
            c"cusparseCreate(&sh)".as_ptr()
        );
        // CUSPARSE_INDEX_32I=2, CUSPARSE_INDEX_BASE_ZERO=0, CUDA_R_32F=0
        check!(cusparseCreateCsr(ptr::addr_of_mut!(matA), SN as i64, SN as i64, nnz as i64, (d_row as usize) as *mut c_void, (d_col as usize) as *mut c_void, (d_val as usize) as *mut c_void, 2, 2, 0, 0), c"cusparseCreateCsr(&matA, SN, SN, nnz, (void *)(uintptr_t)d_row, (void *)(uintptr_t)d_col, (void *)(uintptr_t)d_val, 2, 2, 0, 0)".as_ptr());
        check!(
            cusparseCreateDnVec(
                ptr::addr_of_mut!(vecX),
                SN as i64,
                (d_sx as usize) as *mut c_void,
                0
            ),
            c"cusparseCreateDnVec(&vecX, SN, (void *)(uintptr_t)d_sx, 0)".as_ptr()
        );
        check!(
            cusparseCreateDnVec(
                ptr::addr_of_mut!(vecY),
                SN as i64,
                (d_sy as usize) as *mut c_void,
                0
            ),
            c"cusparseCreateDnVec(&vecY, SN, (void *)(uintptr_t)d_sy, 0)".as_ptr()
        );
        let mut sp_alpha: f32 = 1.0f32;
        let mut sp_beta: f32 = 0.0f32;
        let mut ws_sz: usize = 0;
        // CUSPARSE_OPERATION_NON_TRANSPOSE=0, CUSPARSE_SPMV_ALG_DEFAULT=0
        check!(
            cusparseSpMV_bufferSize(
                sh,
                0,
                ptr::addr_of_mut!(sp_alpha) as *const c_void,
                matA,
                vecX,
                ptr::addr_of_mut!(sp_beta) as *const c_void,
                vecY,
                0,
                0,
                ptr::addr_of_mut!(ws_sz)
            ),
            c"cusparseSpMV_bufferSize(sh, 0, &sp_alpha, matA, vecX, &sp_beta, vecY, 0, 0, &ws_sz)"
                .as_ptr()
        );
        if ws_sz > 0 {
            check!(
                cuMemAlloc(ptr::addr_of_mut!(d_ws), ws_sz),
                c"cuMemAlloc(&d_ws, ws_sz)".as_ptr()
            );
        }
        check!(cusparseSpMV(sh, 0, ptr::addr_of_mut!(sp_alpha) as *const c_void, matA, vecX, ptr::addr_of_mut!(sp_beta) as *const c_void, vecY, 0, 0, (d_ws as usize) as *mut c_void), c"cusparseSpMV(sh, 0, &sp_alpha, matA, vecX, &sp_beta, vecY, 0, 0, (void *)(uintptr_t)d_ws)".as_ptr());
        check!(cuCtxSynchronize(), c"cuCtxSynchronize()".as_ptr());
        check!(
            cuMemcpyDtoH(
                ptr::addr_of_mut!(h_y) as *mut f32 as *mut c_void,
                d_sy,
                mem::size_of::<[f32; 64]>()
            ),
            c"cuMemcpyDtoH(h_y, d_sy, sizeof(h_y))".as_ptr()
        );
        cusparse_digest = 2166136261;
        cusparse_ok = 1;
        {
            let mut r: c_int = 0;
            while r < SN {
                let exp: f32 = (4.0f32 * h_x[(r) as usize]
                    - (if r > 0 { h_x[(r - 1) as usize] } else { 0.0f32 }))
                    - (if r + 1 < SN {
                        h_x[(r + 1) as usize]
                    } else {
                        0.0f32
                    });
                if h_y[(r) as usize] != exp {
                    cusparse_ok = 0;
                }
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(h_y[(r) as usize]) as *const c_void,
                    4,
                );
                cusparse_digest ^= bits;
                cusparse_digest = cusparse_digest.wrapping_mul(16777619);
                r += 1;
            }
        }
        check!(
            cusparseDestroyDnVec(vecY),
            c"cusparseDestroyDnVec(vecY)".as_ptr()
        );
        check!(
            cusparseDestroyDnVec(vecX),
            c"cusparseDestroyDnVec(vecX)".as_ptr()
        );
        check!(
            cusparseDestroySpMat(matA),
            c"cusparseDestroySpMat(matA)".as_ptr()
        );
        check!(cusparseDestroy(sh), c"cusparseDestroy(sh)".as_ptr());
        if d_ws != 0 {
            check!(cuMemFree(d_ws), c"cuMemFree(d_ws)".as_ptr());
        }
        check!(cuMemFree(d_sy), c"cuMemFree(d_sy)".as_ptr());
        check!(cuMemFree(d_sx), c"cuMemFree(d_sx)".as_ptr());
        check!(cuMemFree(d_val), c"cuMemFree(d_val)".as_ptr());
        check!(cuMemFree(d_col), c"cuMemFree(d_col)".as_ptr());
        check!(cuMemFree(d_row), c"cuMemFree(d_row)".as_ptr());
    }
    // 1ah (v19): Real unmodified cuSOLVER (32x32 LU factorization + linear solve)
    let mut cusolver_ok: c_int = 0;
    let mut cusolver_digest: u32 = 0;
    let mut cusolver: *mut c_void = dlopen(c"libcusolver.so.11".as_ptr(), RTLD_NOW);
    if cusolver.is_null() {
        cusolver = dlopen(c"libcusolver.so.12".as_ptr(), RTLD_NOW);
    }
    if !cusolver.is_null() {
        let cusolverDnCreate: unsafe extern "C" fn(*mut cusolverDnHandle_t) -> c_int =
            load_symbol(cusolver, c"cusolverDnCreate".as_ptr());
        let cusolverDnDestroy: unsafe extern "C" fn(cusolverDnHandle_t) -> c_int =
            load_symbol(cusolver, c"cusolverDnDestroy".as_ptr());
        let cusolverDnSgetrf_bufferSize: unsafe extern "C" fn(
            cusolverDnHandle_t,
            c_int,
            c_int,
            *mut f32,
            c_int,
            *mut c_int,
        ) -> c_int = load_symbol(cusolver, c"cusolverDnSgetrf_bufferSize".as_ptr());
        let cusolverDnSgetrf: unsafe extern "C" fn(
            cusolverDnHandle_t,
            c_int,
            c_int,
            *mut f32,
            c_int,
            *mut f32,
            *mut c_int,
            *mut c_int,
        ) -> c_int = load_symbol(cusolver, c"cusolverDnSgetrf".as_ptr());
        let cusolverDnSgetrs: unsafe extern "C" fn(
            cusolverDnHandle_t,
            c_int,
            c_int,
            c_int,
            *const f32,
            c_int,
            *const c_int,
            *mut f32,
            c_int,
            *mut c_int,
        ) -> c_int = load_symbol(cusolver, c"cusolverDnSgetrs".as_ptr());
        let LN: c_int = 32;
        let mut hA: [f32; 1024] = [0.0; 1024];
        let mut hB: [f32; 32] = [0.0; 32];
        {
            let mut c: c_int = 0;
            while c < LN {
                {
                    let mut r: c_int = 0;
                    while r < LN {
                        hA[(c * LN + r) as usize] = if r == c {
                            10.0f32
                        } else {
                            if (r == c - 1) || (r == c + 1) {
                                1.0f32
                            } else {
                                0.0f32
                            }
                        };
                        r += 1;
                    }
                }
                c += 1;
            }
        }
        {
            let mut r: c_int = 0;
            while r < LN {
                // True solution x_i = 1.0f => b_r = sum_c A[r,c]
                hB[(r) as usize] = (10.0f32 + (if r > 0 { 1.0f32 } else { 0.0f32 }))
                    + (if r + 1 < LN { 1.0f32 } else { 0.0f32 });
                r += 1;
            }
        }
        let mut dA: CUdeviceptr = 0;
        let mut dB: CUdeviceptr = 0;
        let mut dIpiv: CUdeviceptr = 0;
        let mut dInfo: CUdeviceptr = 0;
        let mut dWork: CUdeviceptr = 0;
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dA), mem::size_of::<[f32; 1024]>()),
            c"cuMemAlloc(&dA, sizeof(hA))".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dB), mem::size_of::<[f32; 32]>()),
            c"cuMemAlloc(&dB, sizeof(hB))".as_ptr()
        );
        check!(
            cuMemAlloc(
                ptr::addr_of_mut!(dIpiv),
                LN as usize * mem::size_of::<c_int>()
            ),
            c"cuMemAlloc(&dIpiv, LN * sizeof(int))".as_ptr()
        );
        check!(
            cuMemAlloc(ptr::addr_of_mut!(dInfo), mem::size_of::<c_int>()),
            c"cuMemAlloc(&dInfo, sizeof(int))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                dA,
                ptr::addr_of_mut!(hA) as *mut f32 as *const c_void,
                mem::size_of::<[f32; 1024]>()
            ),
            c"cuMemcpyHtoD(dA, hA, sizeof(hA))".as_ptr()
        );
        check!(
            cuMemcpyHtoD(
                dB,
                ptr::addr_of_mut!(hB) as *mut f32 as *const c_void,
                mem::size_of::<[f32; 32]>()
            ),
            c"cuMemcpyHtoD(dB, hB, sizeof(hB))".as_ptr()
        );
        let mut luh: cusolverDnHandle_t = ptr::null_mut();
        check!(
            cusolverDnCreate(ptr::addr_of_mut!(luh)),
            c"cusolverDnCreate(&luh)".as_ptr()
        );
        let mut lwork: c_int = 0;
        check!(
            cusolverDnSgetrf_bufferSize(
                luh,
                LN,
                LN,
                (dA as usize) as *mut f32,
                LN,
                ptr::addr_of_mut!(lwork)
            ),
            c"cusolverDnSgetrf_bufferSize(luh, LN, LN, (float *)(uintptr_t)dA, LN, &lwork)"
                .as_ptr()
        );
        if lwork < 1 {
            lwork = 1;
        }
        check!(
            cuMemAlloc(
                ptr::addr_of_mut!(dWork),
                lwork as usize * mem::size_of::<f32>()
            ),
            c"cuMemAlloc(&dWork, (size_t)lwork * sizeof(float))".as_ptr()
        );
        check!(cusolverDnSgetrf(luh, LN, LN, (dA as usize) as *mut f32, LN, (dWork as usize) as *mut f32, (dIpiv as usize) as *mut c_int, (dInfo as usize) as *mut c_int), c"cusolverDnSgetrf(luh, LN, LN, (float *)(uintptr_t)dA, LN, (float *)(uintptr_t)dWork, (int *)(uintptr_t)dIpiv, (int *)(uintptr_t)dInfo)".as_ptr());
        check!(cusolverDnSgetrs(luh, 0, LN, 1, (dA as usize) as *const f32, LN, (dIpiv as usize) as *const c_int, (dB as usize) as *mut f32, LN, (dInfo as usize) as *mut c_int), c"cusolverDnSgetrs(luh, 0 , LN, 1, (const float *)(uintptr_t)dA, LN, (const int *)(uintptr_t)dIpiv, (float *)(uintptr_t)dB, LN, (int *)(uintptr_t)dInfo)".as_ptr());
        // CUBLAS_OP_N
        check!(cuCtxSynchronize(), c"cuCtxSynchronize()".as_ptr());
        let mut hInfo: c_int = -1;
        check!(
            cuMemcpyDtoH(
                ptr::addr_of_mut!(hInfo) as *mut c_void,
                dInfo,
                mem::size_of::<c_int>()
            ),
            c"cuMemcpyDtoH(&hInfo, dInfo, sizeof(hInfo))".as_ptr()
        );
        check!(
            cuMemcpyDtoH(
                ptr::addr_of_mut!(hB) as *mut f32 as *mut c_void,
                dB,
                mem::size_of::<[f32; 32]>()
            ),
            c"cuMemcpyDtoH(hB, dB, sizeof(hB))".as_ptr()
        );
        cusolver_digest = 2166136261;
        cusolver_ok = (hInfo == 0) as c_int;
        {
            let mut r: c_int = 0;
            while r < LN {
                let mut diff: f32 = hB[(r) as usize] - 1.0f32;
                if diff < 0.0f32 {
                    diff = -(diff);
                }
                if !(diff < 9.99999974E-5f32) {
                    cusolver_ok = 0;
                }
                let mut bits: u32 = 0;
                memcpy(
                    ptr::addr_of_mut!(bits) as *mut c_void,
                    ptr::addr_of_mut!(hB[(r) as usize]) as *const c_void,
                    4,
                );
                cusolver_digest ^= bits;
                cusolver_digest = cusolver_digest.wrapping_mul(16777619);
                r += 1;
            }
        }
        check!(cusolverDnDestroy(luh), c"cusolverDnDestroy(luh)".as_ptr());
        check!(cuMemFree(dWork), c"cuMemFree(dWork)".as_ptr());
        check!(cuMemFree(dInfo), c"cuMemFree(dInfo)".as_ptr());
        check!(cuMemFree(dIpiv), c"cuMemFree(dIpiv)".as_ptr());
        check!(cuMemFree(dB), c"cuMemFree(dB)".as_ptr());
        check!(cuMemFree(dA), c"cuMemFree(dA)".as_ptr());
    }
    let mut popped: CUcontext = ptr::null_mut();
    let mut cur: CUcontext = ptr::null_mut();
    check!(
        cuCtxPopCurrent(ptr::addr_of_mut!(popped)),
        c"cuCtxPopCurrent(&popped)".as_ptr()
    );
    check!(
        cuCtxGetCurrent(ptr::addr_of_mut!(cur)),
        c"cuCtxGetCurrent(&cur)".as_ptr()
    );
    let mut ctx_stack_ok: c_int = ((popped == ctx) && (cur == ptr::null_mut())) as c_int;
    check!(
        cuCtxPushCurrent(popped),
        c"cuCtxPushCurrent(popped)".as_ptr()
    );
    check!(
        cuCtxGetCurrent(ptr::addr_of_mut!(cur)),
        c"cuCtxGetCurrent(&cur)".as_ptr()
    );
    ctx_stack_ok = ((ctx_stack_ok != 0) && (cur == ctx)) as c_int;
    let mut bad_ptr: CUdeviceptr = 0;
    let err_oom: c_int = cuMemAlloc(ptr::addr_of_mut!(bad_ptr), (1u64 << 50) as usize);
    let mut bad_attr: c_int = 0;
    let err_inv_attr: c_int = cuDeviceGetAttribute(ptr::addr_of_mut!(bad_attr), 999999, dev);
    let err_free0: c_int = cuMemFree(0);
    check!(cuEventDestroy(ev), c"cuEventDestroy(ev)".as_ptr());
    check!(cuStreamDestroy(stream), c"cuStreamDestroy(stream)".as_ptr());
    check!(cuModuleUnload(module), c"cuModuleUnload(mod)".as_ptr());
    check!(cuMemFree(d_buf), c"cuMemFree(d_buf)".as_ptr());
    check!(cuCtxDestroy(ctx), c"cuCtxDestroy(ctx)".as_ptr());
    // Test 2: Second context create/destroy cycle + Primary Context retain/state/release
    let mut ctx2: CUcontext = ptr::null_mut();
    check!(
        cuCtxCreate(ptr::addr_of_mut!(ctx2), 0, dev),
        c"cuCtxCreate(&ctx2, 0, dev)".as_ptr()
    );
    let mut d2: CUdeviceptr = 0;
    check!(
        cuMemAlloc(ptr::addr_of_mut!(d2), 4096),
        c"cuMemAlloc(&d2, 4096)".as_ptr()
    );
    check!(
        cuMemsetD32(d2, 3405691582, 1024),
        c"cuMemsetD32(d2, 0xCAFEBABEu, 1024)".as_ptr()
    );
    let mut w0: u32 = 0;
    check!(
        cuMemcpyDtoH(
            ptr::addr_of_mut!(w0) as *mut c_void,
            d2,
            mem::size_of::<u32>()
        ),
        c"cuMemcpyDtoH(&w0, d2, sizeof(w0))".as_ptr()
    );
    let ctx2_ok: c_int = (w0 == 3405691582) as c_int;
    check!(cuMemFree(d2), c"cuMemFree(d2)".as_ptr());
    check!(cuCtxDestroy(ctx2), c"cuCtxDestroy(ctx2)".as_ptr());
    let mut pctx: CUcontext = ptr::null_mut();
    let mut pflags: c_uint = 0;
    let mut pactive0: c_int = 0;
    let mut pactive1: c_int = 0;
    check!(
        cuDevicePrimaryCtxRetain(ptr::addr_of_mut!(pctx), dev),
        c"cuDevicePrimaryCtxRetain(&pctx, dev)".as_ptr()
    );
    check!(
        cuDevicePrimaryCtxGetState(dev, ptr::addr_of_mut!(pflags), ptr::addr_of_mut!(pactive0)),
        c"cuDevicePrimaryCtxGetState(dev, &pflags, &pactive0)".as_ptr()
    );
    check!(
        cuDevicePrimaryCtxRelease(dev),
        c"cuDevicePrimaryCtxRelease(dev)".as_ptr()
    );
    check!(
        cuDevicePrimaryCtxGetState(dev, ptr::addr_of_mut!(pflags), ptr::addr_of_mut!(pactive1)),
        c"cuDevicePrimaryCtxGetState(dev, &pflags, &pactive1)".as_ptr()
    );
    let primary_ctx_ok: c_int =
        (((pctx != ptr::null_mut()) && (pactive0 == 1)) && (pactive1 == 0)) as c_int;
    let all_ok: c_int = ((((((((((((((((((((((((((((((((((((memset_ok
        != 0)
        && (h2d_d2h_ok != 0))
        && (d2d_16m_ok != 0))
        && (zerocopy_ok != 0))
        && (meminfo_64m_ok != 0))
        && (memcpy2d_ok != 0))
        && (shmem_atomic_ok != 0))
        && (pitch_async_ok != 0))
        && (wmma_shfl_ok != 0))
        && (cublas_ok != 0))
        && (cufft_ok != 0))
        && (curand_ok != 0))
        && (cublaslt_ok != 0))
        && (mp_ok != 0))
        && (ptr_attr_ok != 0))
        && (event_query_ok != 0))
        && (host_func_ok != 0))
        && (host_reg_ok != 0))
        && (addr_range_ok != 0))
        && (ctx_func_attr_ok != 0))
        && (uvm_managed_ok != 0))
        && (global_sym_ok != 0))
        && (tex2d_ok != 0))
        && (surf3d_ok != 0))
        && (stream_memop_ok != 0))
        && (graph_mem_ok != 0))
        && ((ipc_unsupported != 0) || ((mp_ipc_ok != 0) && (ipc_event_ok != 0))))
        && (cufft2d_ok != 0))
        && (graph_child_ok != 0))
        && (multi_ctx_ok != 0))
        && (nvrtc_ok != 0))
        && (cusparse_ok != 0))
        && (cusolver_ok != 0))
        && (ctx_stack_ok != 0))
        && (ctx2_ok != 0))
        && (primary_ctx_ok != 0)) as c_int;
    printf(c"{\"passed\":%s,\"driver_version\":%d,\"device_name\":\"%s\",\"uuid\":\"%s\",\"total_mem\":%zu,".as_ptr(), if all_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, (drv_ver) as c_int, ptr::addr_of_mut!(name) as *mut c_char, ptr::addr_of_mut!(uuid_hex) as *mut c_char, (total_mem) as usize);
    printf(c"\"attributes\":{".as_ptr());
    {
        let mut i: usize = 0;
        while i < nattrs {
            printf(
                c"\"%s\":%d%s".as_ptr(),
                attrs[i].k,
                (attr_vals[i]) as c_int,
                if i + 1 < nattrs {
                    c",".as_ptr()
                } else {
                    c"".as_ptr()
                },
            );
            i += 1;
        }
    }
    printf(c"},\"memset_ok\":%s,\"h2d_d2h_ok\":%s,\"d2d_16m_ok\":%s,\"zerocopy_ok\":%s,\"meminfo_64m_ok\":%s,\"memcpy2d_ok\":%s,\"shmem_atomic_ok\":%s,\"pitch_async_ok\":%s,\"wmma_shfl_ok\":%s,\"cublas_ok\":%s,\"cufft_ok\":%s,\"curand_ok\":%s,\"cublaslt_ok\":%s,\"mp_ok\":%s,\"ptr_attr_ok\":%s,\"event_query_ok\":%s,\"host_func_ok\":%s,\"host_reg_ok\":%s,\"addr_range_ok\":%s,\"ctx_func_attr_ok\":%s,\"uvm_managed_ok\":%s,\"global_sym_ok\":%s,\"tex2d_ok\":%s,\"surf3d_ok\":%s,\"stream_memop_ok\":%s,\"graph_mem_ok\":%s,\"mp_ipc_ok\":%s,\"ipc_event_ok\":%s,\"cufft2d_ok\":%s,\"graph_child_ok\":%s,\"multi_ctx_ok\":%s,\"nvrtc_ok\":%s,\"cusparse_ok\":%s,\"cusolver_ok\":%s,\"ctx_stack_ok\":%s,\"ctx2_ok\":%s,\"primary_ctx_ok\":%s,\"shmem_atomic_total\":%u,\"fp64_3d_digest\":\"0x%016llx\",\"multistream_digest\":\"0x%08x\",\"graph_digest\":\"0x%08x\",\"coop_digest\":\"0x%08x\",\"capture_digest\":\"0x%08x\",\"vmm_granularity\":%zu,\"vmm_digest\":\"0x%08x\",\"async_pool_digest\":\"0x%08x\",\"cublas_sgemm_digest\":\"0x%08x\",\"cublas_tensor_digest\":\"0x%08x\",\"cublas_batched_digest\":\"0x%08x\",\"cufft_digest\":\"0x%08x\",\"cufft2d_digest\":\"0x%08x\",\"curand_digest\":\"0x%08x\",\"cublaslt_digest\":\"0x%08x\",\"uvm_managed_digest\":\"0x%08x\",\"global_sym_digest\":\"0x%08x\",\"tex2d_digest\":\"0x%08x\",\"surf3d_digest\":\"0x%08x\",\"graph_mem_digest\":\"0x%08x\",\"graph_child_digest\":\"0x%08x\",\"multi_ctx_digest\":\"0x%08x\",\"nvrtc_digest\":\"0x%08x\",\"cusparse_digest\":\"0x%08x\",\"cusolver_digest\":\"0x%08x\",\"fn_max_threads\":%d,\"fn_num_regs\":%d,\"prio_lo\":%d,\"prio_hi\":%d,\"occ_blocks\":%d,\"err_oom\":%d,\"err_inv_attr\":%d,\"err_free0\":%d,\"concurrent_managed_access\":%d,\"uvm_advise_prefetch_skipped\":%s,\"ipc_unsupported\":%s,".as_ptr(), if memset_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if h2d_d2h_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if d2d_16m_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if zerocopy_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if meminfo_64m_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if memcpy2d_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if shmem_atomic_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if pitch_async_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if wmma_shfl_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if cublas_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if cufft_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if curand_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if cublaslt_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if mp_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if ptr_attr_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if event_query_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if host_func_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if host_reg_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if addr_range_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if ctx_func_attr_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if uvm_managed_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if global_sym_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if tex2d_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if surf3d_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if stream_memop_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if graph_mem_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if mp_ipc_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if ipc_event_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if cufft2d_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if graph_child_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if multi_ctx_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if nvrtc_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if cusparse_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if cusolver_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if ctx_stack_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if ctx2_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, if primary_ctx_ok != 0 { c"true".as_ptr() } else { c"false".as_ptr() }, (sum_out[0]) as u32, (fp64_digest) as u64, (multistream_digest) as u32, (graph_digest) as u32, (coop_digest) as u32, (cap_digest) as u32, (vmm_gran) as usize, (vmm_digest) as u32, (async_pool_digest) as u32, (cublas_sgemm_digest) as u32, (cublas_tensor_digest) as u32, (cublas_batched_digest) as u32, (cufft_digest) as u32, (cufft2d_digest) as u32, (curand_digest) as u32, (cublaslt_digest) as u32, (uvm_managed_digest) as u32, (global_sym_digest) as u32, (tex2d_digest) as u32, (surf3d_digest) as u32, (graph_mem_digest) as u32, (graph_child_digest) as u32, (multi_ctx_digest) as u32, (nvrtc_digest) as u32, (cusparse_digest) as u32, (cusolver_digest) as u32, (fn_max_threads) as c_int, (fn_num_regs) as c_int, (prio_lo) as c_int, (prio_hi) as c_int, (occ_blocks) as c_int, (err_oom) as c_int, (err_inv_attr) as c_int, (err_free0) as c_int, (concurrent_managed) as c_int, if concurrent_managed != 0 { c"false".as_ptr() } else { c"true".as_ptr() }, if ipc_unsupported != 0 { c"true".as_ptr() } else { c"false".as_ptr() });
    if coop_skipped {
        printf(c"\"coop_skipped\":true,".as_ptr());
    }
    if wmma_skipped {
        printf(c"\"wmma_shfl_skipped\":true,".as_ptr());
    }
    printf(
        c"\"kernel_digests\":[\"0x%08x\",\"0x%08x\",\"0x%08x\",\"0x%08x\"]}\n".as_ptr(),
        (digests[0]) as u32,
        (digests[1]) as u32,
        (digests[2]) as u32,
        (digests[3]) as u32,
    );
    return if all_ok != 0 { 0 } else { 1 };
}

#[cfg(test)]
mod ptx_target_tests {
    use super::*;
    #[test]
    fn ptx_target() {
        for source in [PTX_SHMEM_ATOMIC, PTX_FP64_3D_DYNSHMEM, PTX_GLOBAL_AND_TEX, PTX_WMMA_SHFL] {
            assert_eq!(ptx_for_device(source, 7, 0).as_bytes(), source.to_bytes());
            assert_eq!(ptx_for_device(source, 8, 6).as_bytes(), source.to_bytes());
            for (major, minor) in [(6, 1), (6, 0), (5, 2)] {
                let got = ptx_for_device(source, major, minor);
                let mut want = source.to_bytes().to_vec();
                let at = want.windows(14).position(|w| w == b".target sm_70\n").unwrap();
                want[at + 11] = b'0' + major as u8;
                want[at + 12] = b'0' + minor as u8;
                assert_eq!(got.as_bytes(), want);
            }
        }
    }
}
