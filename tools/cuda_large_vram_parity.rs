// SPDX-License-Identifier: MIT
//! CUDA parity for 4.5 GiB of VRAM, FP16 GEMM, 3D FFT, and a 512-node graph.
//! Build: rustc --edition=2024 -O tools/cuda_large_vram_parity.rs -o target/hardware-hello/cuda-large-vram-parity

mod cuda_uvm_probe;

use cuda_uvm_probe::{
    argument, digest_word, entry_points, Context, Device, DevicePtr, Function, Library, Module,
    Status, Stream,
};
use std::{
    cmp::Ordering,
    env,
    ffi::{c_char, c_void, CStr},
    panic::Location,
    process::ExitCode,
    ptr,
};

const HASH_OFFSET: u32 = 2166136261;
const MIB: usize = 1 << 20;
const DEVICE_MEMORY: i32 = 2;
const CUDA_R_32F: i32 = 0;
const CUDA_R_16F: i32 = 2;
const CUBLAS_OP_N: i32 = 0;
const CUBLAS_GEMM_DEFAULT_TENSOR_OP: i32 = 99;
const CUFFT_C2C: i32 = 0x29;
const CUFFT_FORWARD: i32 = -1;
const CUFFT_INVERSE: i32 = 1;
type Graph = *mut c_void;
type Node = *mut c_void;
type GraphExec = *mut c_void;
type BlasHandle = *mut c_void;

#[repr(C)]
struct KernelNode {
    function: Function,
    grid: [u32; 3],
    block: [u32; 3],
    shared_bytes: u32,
    arguments: *mut *mut c_void,
    extra: *mut *mut c_void,
}

#[repr(C)]
struct CopyEndpoint {
    x_bytes: usize,
    y: usize,
    z: usize,
    lod: usize,
    memory_type: i32,
    host: *mut c_void,
    device: DevicePtr,
    array: *mut c_void,
    reserved: *mut c_void,
    pitch: usize,
    height: usize,
}

impl CopyEndpoint {
    fn device(device: DevicePtr) -> Self {
        Self {
            x_bytes: 0,
            y: 0,
            z: 0,
            lod: 0,
            memory_type: DEVICE_MEMORY,
            host: ptr::null_mut(),
            device,
            array: ptr::null_mut(),
            reserved: ptr::null_mut(),
            pitch: 0,
            height: 0,
        }
    }
}

#[repr(C)]
struct Copy3d {
    source: CopyEndpoint,
    dest: CopyEndpoint,
    width_bytes: usize,
    height: usize,
    depth: usize,
}

const _: () = {
    assert!(size_of::<KernelNode>() == 56);
    assert!(std::mem::offset_of!(KernelNode, arguments) == 40);
    assert!(size_of::<CopyEndpoint>() == 88);
    assert!(std::mem::offset_of!(CopyEndpoint, device) == 48);
    assert!(size_of::<Copy3d>() == 200);
};

entry_points! {
    Cuda {
        init: fn(u32) = c"cuInit";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        context_create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        context_destroy: fn(Context) = c"cuCtxDestroy_v2";
        context_current: fn(Context) = c"cuCtxSetCurrent";
        context_sync: fn() = c"cuCtxSynchronize";
        memory_info: fn(*mut usize, *mut usize) = c"cuMemGetInfo_v2";
        alloc: fn(*mut DevicePtr, usize) = c"cuMemAlloc_v2";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        memset: fn(DevicePtr, u32, usize) = c"cuMemsetD32_v2";
        upload: fn(DevicePtr, *const c_void, usize) = c"cuMemcpyHtoD_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        copy: fn(DevicePtr, DevicePtr, usize) = c"cuMemcpyDtoD_v2";
        module_load: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        module_unload: fn(Module) = c"cuModuleUnload";
        module_function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        launch: fn(Function, u32, u32, u32, u32, u32, u32, u32, Stream, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
        stream_create: fn(*mut Stream, u32) = c"cuStreamCreate";
        stream_sync: fn(Stream) = c"cuStreamSynchronize";
        stream_destroy: fn(Stream) = c"cuStreamDestroy_v2";
        graph_create: fn(*mut Graph, u32) = c"cuGraphCreate";
        graph_kernel: fn(*mut Node, Graph, *const Node, usize, *const KernelNode) = c"cuGraphAddKernelNode";
        graph_copy: fn(*mut Node, Graph, *const Node, usize, *const Copy3d, Context) = c"cuGraphAddMemcpyNode";
        graph_instantiate: fn(*mut GraphExec, Graph, u64) = c"cuGraphInstantiateWithFlags";
        graph_launch: fn(GraphExec, Stream) = c"cuGraphLaunch";
        graph_exec_destroy: fn(GraphExec) = c"cuGraphExecDestroy";
        graph_destroy: fn(Graph) = c"cuGraphDestroy";
    }
}

entry_points! {
    Blas {
        create: fn(*mut BlasHandle) = c"cublasCreate_v2";
        destroy: fn(BlasHandle) = c"cublasDestroy_v2";
        gemm_ex: fn(BlasHandle, i32, i32, i32, i32, i32,
            *const c_void, *const c_void, i32, i32, *const c_void, i32, i32,
            *const c_void, *mut c_void, i32, i32, i32, i32) = c"cublasGemmEx";
    }
}

entry_points! {
    Fft {
        plan: fn(*mut i32, i32, i32, i32, i32) = c"cufftPlan3d";
        execute: fn(i32, *mut c_void, *mut c_void, i32) = c"cufftExecC2C";
        destroy: fn(i32) = c"cufftDestroy";
    }
}

struct Failure {
    message: String,
    exit: u8,
}

impl Failure {
    fn setup(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit: 2,
        }
    }
}

#[track_caller]
fn check(kind: &str, status: Status, call: &str) -> Result<(), Failure> {
    if status == 0 {
        return Ok(());
    }
    let location = Location::caller();
    Err(Failure {
        message: format!(
            "{kind} error {status} at {}:{}: {call}",
            location.file(),
            location.line()
        ),
        exit: 1,
    })
}

struct ScopedLibrary(Option<Library>);

impl Drop for ScopedLibrary {
    fn drop(&mut self) {
        // The symbols loaded in run() do not escape this scope.
        if let Some(lib) = self.0.take() {
            unsafe { lib.close() };
        }
    }
}

impl std::ops::Deref for ScopedLibrary {
    type Target = Library;
    fn deref(&self) -> &Library {
        self.0.as_ref().unwrap()
    }
}

// Keep the first failure and execute every outstanding release, including
// when a later allocation or CUDA call exits the probe early.
#[derive(Default)]
struct Teardown(std::cell::Cell<Status>);
impl Teardown {
    fn record(&self, rc: Status) {
        if self.0.get() == 0 {
            self.0.set(rc);
        }
    }
    fn defer(&self, release: impl FnOnce() -> Status) -> impl Drop {
        struct Guard<F: FnOnce()>(Option<F>);
        impl<F: FnOnce()> Drop for Guard<F> {
            fn drop(&mut self) {
                (self.0.take().unwrap())();
            }
        }
        Guard(Some(move || self.record(release())))
    }
}

fn library(name: &CStr) -> Result<ScopedLibrary, Failure> {
    Library::cuda_runtime(name)
        .map(|lib| ScopedLibrary(Some(lib)))
        .map_err(|err| Failure::setup(format!("dlopen({}) failed: {err}", name.to_string_lossy())))
}

fn host<T: Default + Clone>(words: usize, message: &'static str) -> Result<Vec<T>, Failure> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(words)
        .map_err(|_| Failure::setup(message))?;
    values.resize(words, T::default());
    Ok(values)
}

impl Cuda {
    fn allocate(&self, bytes: usize) -> Result<DevicePtr, Failure> {
        let mut address = 0;
        check(
            "CUDA",
            unsafe { (self.alloc)(&mut address, bytes) },
            "cuMemAlloc",
        )?;
        Ok(address)
    }

    fn upload_slice<T>(&self, address: DevicePtr, values: &[T]) -> Result<(), Failure> {
        check(
            "CUDA",
            unsafe { (self.upload)(address, values.as_ptr().cast(), size_of_val(values)) },
            "cuMemcpyHtoD",
        )
    }

    fn download_slice<T>(&self, address: DevicePtr, values: &mut [T]) -> Result<(), Failure> {
        check(
            "CUDA",
            unsafe { (self.download)(values.as_mut_ptr().cast(), address, size_of_val(values)) },
            "cuMemcpyDtoH",
        )
    }
}

const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry fill_vram_u32(
    .param .u64 dst_ptr,
    .param .u64 count,
    .param .u32 buf_id
) {
    .reg .u32 %r<10>;
    .reg .u64 %rd<10>;
    .reg .pred %p<2>;
    ld.param.u64 %rd1, [dst_ptr];
    ld.param.u64 %rd2, [count];
    ld.param.u32 %r1, [buf_id];
    shl.b32 %r2, %r1, 28;
    mov.u32 %r3, %ctaid.x;
    mov.u32 %r4, %ntid.x;
    mov.u32 %r5, %tid.x;
    mad.lo.u32 %r6, %r3, %r4, %r5;
    cvt.u64.u32 %rd3, %r6;
    mov.u32 %r7, %nctaid.x;
    mul.wide.u32 %rd4, %r7, %r4;
LOOP:
    setp.ge.u64 %p1, %rd3, %rd2;
    @%p1 bra DONE;
    cvt.u32.u64 %r8, %rd3;
    mul.lo.u32 %r9, %r8, 2654435761;
    xor.b32 %r9, %r9, %r2;
    xor.b32 %r9, %r9, 0xA5A55A5A;
    shl.b64 %rd5, %rd3, 2;
    add.u64 %rd6, %rd1, %rd5;
    st.global.u32 [%rd6], %r9;
    add.u64 %rd3, %rd3, %rd4;
    bra LOOP;
DONE:
    ret;
}

.visible .entry graph_lcg_step(
    .param .u64 src_ptr,
    .param .u64 dst_ptr,
    .param .u32 count,
    .param .u32 step
) {
    .reg .u32 %r<10>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    ld.param.u64 %rd1, [src_ptr];
    ld.param.u64 %rd2, [dst_ptr];
    ld.param.u32 %r1, [count];
    ld.param.u32 %r2, [step];
    mov.u32 %r3, %ctaid.x;
    mov.u32 %r4, %ntid.x;
    mov.u32 %r5, %tid.x;
    mad.lo.u32 %r6, %r3, %r4, %r5;
    setp.ge.u32 %p1, %r6, %r1;
    @%p1 bra DONE2;
    mul.wide.u32 %rd3, %r6, 4;
    add.u64 %rd4, %rd1, %rd3;
    add.u64 %rd5, %rd2, %rd3;
    ld.global.u32 %r7, [%rd4];
    mad.lo.u32 %r8, %r7, 1664525, 1013904223;
    xor.b32 %r8, %r8, %r2;
    st.global.u32 [%rd5], %r8;
DONE2:
    ret;
}
";

#[derive(Default)]
struct Sample {
    ok: bool,
    digest: u32,
}

struct Vram {
    skipped: bool,
    sample: Sample,
    total: usize,
    free_before: usize,
    free_after: usize,
}

fn large_vram(cleanup: &Teardown, cuda: &Cuda, fill: Function) -> Result<Vram, Failure> {
    const BUFFER_BYTES: usize = 1536 * MIB;
    const COPY_BYTES: usize = 512 * MIB;
    const COPY_OFFSET: u64 = 512 * MIB as u64;
    const WINDOW_BYTES: usize = 64 << 10;
    let (mut free_before, mut total) = (0, 0);
    check(
        "CUDA",
        unsafe { (cuda.memory_info)(&mut free_before, &mut total) },
        "cuMemGetInfo",
    )?;
    if free_before < 3 * BUFFER_BYTES + 64 * MIB {
        return Ok(Vram {
            skipped: true,
            sample: Sample {
                ok: false,
                digest: HASH_OFFSET,
            },
            total,
            free_before,
            free_after: free_before,
        });
    }
    let mut buffers = [0; 3];
    let mut releases = Vec::with_capacity(3);
    for slot in &mut buffers {
        let address = cuda.allocate(BUFFER_BYTES)?;
        *slot = address;
        releases.push(cleanup.defer(move || unsafe { (cuda.free)(address) }));
    }
    let (mut free_after, mut latest_total) = (0, 0);
    check(
        "CUDA",
        unsafe { (cuda.memory_info)(&mut free_after, &mut latest_total) },
        "cuMemGetInfo",
    )?;
    let room = free_before
        .checked_sub(free_after)
        .is_some_and(|bytes| bytes >= 3 * BUFFER_BYTES);

    for (index, &address) in buffers.iter().enumerate() {
        let mut address = address;
        let mut words = (BUFFER_BYTES / size_of::<u32>()) as u64;
        let mut id = index as u32;
        let mut arguments = [
            argument(&mut address),
            argument(&mut words),
            argument(&mut id),
        ];
        check(
            "CUDA",
            unsafe {
                (cuda.launch)(
                    fill,
                    4096,
                    1,
                    1,
                    256,
                    1,
                    1,
                    0,
                    ptr::null_mut(),
                    arguments.as_mut_ptr(),
                    ptr::null_mut(),
                )
            },
            "cuLaunchKernel(fill_vram_u32)",
        )?;
    }
    check("CUDA", unsafe { (cuda.context_sync)() }, "cuCtxSynchronize")?;
    check(
        "CUDA",
        unsafe {
            (cuda.copy)(
                buffers[0] + COPY_OFFSET,
                buffers[2] + COPY_OFFSET,
                COPY_BYTES,
            )
        },
        "cuMemcpyDtoD",
    )?;
    check("CUDA", unsafe { (cuda.context_sync)() }, "cuCtxSynchronize")?;

    let mut values = host::<u32>(WINDOW_BYTES / size_of::<u32>(), "malloc(WIN_BYTES) failed")?;
    let mut pattern_ok = true;
    let mut digest = HASH_OFFSET;
    let windows = [
        (0, 0, 0),
        (0, COPY_OFFSET, 2),
        (1, 0, 1),
        (2, 0, 2),
        (2, 1434 * MIB as u64, 2),
    ];
    for (window, (buffer, offset, id)) in windows.into_iter().enumerate() {
        values.fill(0);
        cuda.download_slice(buffers[buffer] + offset, &mut values)?;
        let base_word = (offset / size_of::<u32>() as u64) as u32;
        for (index, &actual) in values.iter().enumerate() {
            let word = base_word + index as u32;
            let expected = (id << 28) ^ word.wrapping_mul(2654435761) ^ 0xA5A55A5A;
            if actual != expected && pattern_ok {
                eprintln!(
                    "VRAM mismatch win={window} j={index} got=0x{actual:08x} exp=0x{expected:08x}"
                );
                pattern_ok = false;
            }
            digest = digest_word(digest, actual);
        }
    }
    Ok(Vram {
        skipped: false,
        sample: Sample {
            ok: room && pattern_ok,
            digest,
        },
        total,
        free_before,
        free_after,
    })
}

fn gemm(cleanup: &Teardown, cuda: &Cuda, lib: &Library) -> Result<Sample, Failure> {
    let blas = Blas::load(lib).map_err(Failure::setup)?;
    let mut handle = ptr::null_mut();
    check(
        "Library",
        unsafe { (blas.create)(&mut handle) },
        "cublasCreate",
    )?;
    let _handle = cleanup.defer(|| unsafe { (blas.destroy)(handle) });

    const DIM: usize = 2048;
    const ELEMENTS: usize = DIM * DIM;
    const F16: [u16; 8] = [
        0x3400, 0x3800, 0x3A00, 0x3C00, 0xB400, 0xB800, 0xBA00, 0x0000,
    ];
    const F32: [f32; 8] = [0.25, 0.50, 0.75, 1.00, -0.25, -0.50, -0.75, 0.00];
    let lut_a = |index: usize| (index * 7 + (index >> 11)) & 7;
    let lut_b = |index: usize| (index * 5 + (index >> 9) + 3) & 7;
    let mut a = host::<u16>(ELEMENTS, "malloc for GEMM failed")?;
    let mut b = host::<u16>(ELEMENTS, "malloc for GEMM failed")?;
    let mut c = host::<f32>(ELEMENTS, "malloc for GEMM failed")?;
    for (index, (a, b)) in a.iter_mut().zip(&mut b).enumerate() {
        *a = F16[lut_a(index)];
        *b = F16[lut_b(index)];
    }

    let da = cuda.allocate(size_of_val(a.as_slice()))?;
    let _da = cleanup.defer(move || unsafe { (cuda.free)(da) });
    let db = cuda.allocate(size_of_val(b.as_slice()))?;
    let _db = cleanup.defer(move || unsafe { (cuda.free)(db) });
    let dc = cuda.allocate(size_of_val(c.as_slice()))?;
    let _dc = cleanup.defer(move || unsafe { (cuda.free)(dc) });
    cuda.upload_slice(da, &a)?;
    cuda.upload_slice(db, &b)?;
    check(
        "CUDA",
        unsafe { (cuda.memset)(dc, 0, ELEMENTS) },
        "cuMemsetD32",
    )?;
    let (alpha, beta) = (1.0f32, 0.0f32);
    let n = DIM as i32;
    check(
        "Library",
        unsafe {
            (blas.gemm_ex)(
                handle,
                CUBLAS_OP_N,
                CUBLAS_OP_N,
                n,
                n,
                n,
                (&raw const alpha).cast(),
                ptr::with_exposed_provenance(da as usize),
                CUDA_R_16F,
                n,
                ptr::with_exposed_provenance(db as usize),
                CUDA_R_16F,
                n,
                (&raw const beta).cast(),
                ptr::with_exposed_provenance_mut(dc as usize),
                CUDA_R_32F,
                n,
                CUDA_R_32F,
                CUBLAS_GEMM_DEFAULT_TENSOR_OP,
            )
        },
        "cublasGemmEx",
    )?;
    cuda.download_slice(dc, &mut c)?;

    // For DIM=2048 the two LUTs repeat every eight rows and two columns.
    // Compute one exact reference tile and check every output against it.
    let mut tile = [[0.0f32; 8]; 2];
    for (col, column) in tile.iter_mut().enumerate() {
        for (row, reference) in column.iter_mut().enumerate() {
            *reference = (0..DIM)
                .map(|k| F32[lut_a(k * DIM + row)] * F32[lut_b(col * DIM + k)])
                .sum();
        }
    }
    let mut ok = true;
    let digest = c
        .iter()
        .enumerate()
        .fold(HASH_OFFSET, |hash, (i, &actual)| {
            let (row, col) = (i % DIM, i / DIM);
            let reference = tile[col % 2][row % 8];
            if ok && actual != reference {
                eprintln!("GEMM mismatch at ({row},{col}): got={actual:.6} ref={reference:.6}");
                ok = false;
            }
            digest_word(hash, actual.to_bits())
        });
    Ok(Sample { ok, digest })
}

fn fft(cleanup: &Teardown, cuda: &Cuda, lib: &Library) -> Result<Sample, Failure> {
    let fft = Fft::load(lib).map_err(Failure::setup)?;
    const DIM: i32 = 64;
    const ELEMENTS: usize = (DIM as usize).pow(3);
    let mut input = host::<f32>(2 * ELEMENTS, "malloc for cuFFT 3D failed")?;
    let mut forward = host::<f32>(2 * ELEMENTS, "malloc for cuFFT 3D failed")?;
    let mut inverse = host::<f32>(2 * ELEMENTS, "malloc for cuFFT 3D failed")?;
    for (index, pair) in input.chunks_exact_mut(2).enumerate() {
        pair[0] = ((index % 13) as i32 - 6) as f32 * 0.25;
        pair[1] = (((index * 7) % 11) as i32 - 5) as f32 * 0.25;
    }
    let device = cuda.allocate(size_of_val(input.as_slice()))?;
    let _device = cleanup.defer(move || unsafe { (cuda.free)(device) });
    let address = ptr::with_exposed_provenance_mut(device as usize);
    cuda.upload_slice(device, &input)?;
    let mut plan = 0;
    check(
        "Library",
        unsafe { (fft.plan)(&mut plan, DIM, DIM, DIM, CUFFT_C2C) },
        "cufftPlan3d",
    )?;
    let _plan = cleanup.defer(|| unsafe { (fft.destroy)(plan) });
    check(
        "Library",
        unsafe { (fft.execute)(plan, address, address, CUFFT_FORWARD) },
        "cufftExecC2C forward",
    )?;
    cuda.download_slice(device, &mut forward)?;
    let digest = forward.iter().fold(HASH_OFFSET, |hash, value| {
        digest_word(hash, value.to_bits())
    });
    check(
        "Library",
        unsafe { (fft.execute)(plan, address, address, CUFFT_INVERSE) },
        "cufftExecC2C inverse",
    )?;
    cuda.download_slice(device, &mut inverse)?;

    let scale = 1.0f32 / ELEMENTS as f32;
    // A round trip can also pass with both transform directions reversed.
    // The imaginary components at +/-NZ/4 distinguish them for this input.
    let quarter = DIM as usize / 4;
    let mut ok = forward.iter().all(|x| x.is_finite())
        && forward[2 * quarter + 1] > forward[2 * (DIM as usize - quarter) + 1];
    if !ok {
        eprintln!("cuFFT forward mismatch: nonfinite output or wrong quarter-frequency order");
    }
    for (index, (&actual, &expected)) in inverse.iter().zip(&input).enumerate() {
        let actual = actual * scale;
        let diff = (actual - expected).abs();
        if diff.partial_cmp(&0.001) != Some(Ordering::Less) {
            eprintln!("cuFFT 3D round-trip mismatch at {index}: got={actual:.6} exp={expected:.6} diff={diff:.6}");
            ok = false;
            break;
        }
    }
    Ok(Sample { ok, digest })
}

fn graph(
    cleanup: &Teardown,
    cuda: &Cuda,
    context: Context,
    graph_kernel: Function,
) -> Result<Sample, Failure> {
    const WORDS: usize = 16384;
    const BYTES: usize = WORDS * size_of::<u32>();
    const STEPS: u32 = 256;
    let mut input = host::<u32>(WORDS, "malloc for Graph512 failed")?;
    let mut output = host::<u32>(WORDS, "malloc for Graph512 failed")?;
    for (index, value) in input.iter_mut().enumerate() {
        *value = (index as u32).wrapping_mul(2654435761) ^ 0x13579BDF;
    }
    let mut source = cuda.allocate(BYTES)?;
    let _source = cleanup.defer(move || unsafe { (cuda.free)(source) });
    let mut dest = cuda.allocate(BYTES)?;
    let _dest = cleanup.defer(move || unsafe { (cuda.free)(dest) });
    cuda.upload_slice(source, &input)?;
    check(
        "CUDA",
        unsafe { (cuda.memset)(dest, 0, WORDS) },
        "cuMemsetD32",
    )?;

    let mut graph = ptr::null_mut();
    check(
        "CUDA",
        unsafe { (cuda.graph_create)(&mut graph, 0) },
        "cuGraphCreate",
    )?;
    let _graph = cleanup.defer(|| unsafe { (cuda.graph_destroy)(graph) });
    let mut previous: Node = ptr::null_mut();
    for mut step in 1..=STEPS {
        let mut words = WORDS as u32;
        let mut arguments = [
            argument(&mut source),
            argument(&mut dest),
            argument(&mut words),
            argument(&mut step),
        ];
        let kernel = KernelNode {
            function: graph_kernel,
            grid: [WORDS as u32 / 256, 1, 1],
            block: [256, 1, 1],
            shared_bytes: 0,
            arguments: arguments.as_mut_ptr(),
            extra: ptr::null_mut(),
        };
        let mut compute = ptr::null_mut();
        let depends = !previous.is_null();
        let dependency = if depends {
            &raw const previous
        } else {
            ptr::null()
        };
        check(
            "CUDA",
            unsafe {
                (cuda.graph_kernel)(
                    &mut compute,
                    graph,
                    dependency,
                    usize::from(depends),
                    &kernel,
                )
            },
            "cuGraphAddKernelNode",
        )?;
        let copy = Copy3d {
            source: CopyEndpoint::device(dest),
            dest: CopyEndpoint::device(source),
            width_bytes: BYTES,
            height: 1,
            depth: 1,
        };
        let mut next = ptr::null_mut();
        check(
            "CUDA",
            unsafe { (cuda.graph_copy)(&mut next, graph, &compute, 1, &copy, context) },
            "cuGraphAddMemcpyNode",
        )?;
        previous = next;
    }
    let mut executable = ptr::null_mut();
    let mut stream = ptr::null_mut();
    check(
        "CUDA",
        unsafe { (cuda.graph_instantiate)(&mut executable, graph, 0) },
        "cuGraphInstantiateWithFlags",
    )?;
    let _executable = cleanup.defer(|| unsafe { (cuda.graph_exec_destroy)(executable) });
    check(
        "CUDA",
        unsafe { (cuda.stream_create)(&mut stream, 0) },
        "cuStreamCreate",
    )?;
    let _stream = cleanup.defer(|| unsafe { (cuda.stream_destroy)(stream) });
    check(
        "CUDA",
        unsafe { (cuda.graph_launch)(executable, stream) },
        "cuGraphLaunch",
    )?;
    check(
        "CUDA",
        unsafe { (cuda.stream_sync)(stream) },
        "cuStreamSynchronize",
    )?;
    cuda.download_slice(source, &mut output)?;

    let mut ok = true;
    let mut digest = HASH_OFFSET;
    for (index, (&start, &actual)) in input.iter().zip(&output).enumerate() {
        let expected = (1..=STEPS).fold(start, |value, step| {
            value.wrapping_mul(1664525).wrapping_add(1013904223) ^ step
        });
        if actual != expected && ok {
            eprintln!("Graph512 mismatch at {index}: got=0x{actual:08x} exp=0x{expected:08x}");
            ok = false;
        }
        digest = digest_word(digest, actual);
    }

    Ok(Sample { ok, digest })
}

fn run() -> Result<bool, Failure> {
    let driver = library(c"libcuda.so.1")?;
    let blas_lib = library(c"libcublas.so.11")?;
    let fft_lib = library(c"libcufft.so.10")?;
    let cuda = Cuda::load(&driver).map_err(Failure::setup)?;
    let cleanup = Teardown::default();
    let mut device = 0;
    let mut context = ptr::null_mut();
    let mut module = ptr::null_mut();
    let (mut fill, mut lcg) = (ptr::null_mut(), ptr::null_mut());
    check("CUDA", unsafe { (cuda.init)(0) }, "cuInit")?;
    check(
        "CUDA",
        unsafe { (cuda.device)(&mut device, 0) },
        "cuDeviceGet",
    )?;
    check(
        "CUDA",
        unsafe { (cuda.context_create)(&mut context, 0, device) },
        "cuCtxCreate",
    )?;
    let _context = cleanup.defer(|| unsafe { (cuda.context_destroy)(context) });
    check(
        "CUDA",
        unsafe { (cuda.module_load)(&mut module, PTX.as_ptr().cast()) },
        "cuModuleLoadData",
    )?;
    let _module = cleanup.defer(|| unsafe { (cuda.module_unload)(module) });
    check(
        "CUDA",
        unsafe { (cuda.module_function)(&mut fill, module, c"fill_vram_u32".as_ptr()) },
        "cuModuleGetFunction(fill_vram_u32)",
    )?;
    check(
        "CUDA",
        unsafe { (cuda.module_function)(&mut lcg, module, c"graph_lcg_step".as_ptr()) },
        "cuModuleGetFunction(graph_lcg_step)",
    )?;

    let vram = large_vram(&cleanup, &cuda, fill)?;
    let gemm = gemm(&cleanup, &cuda, &blas_lib)?;
    let mut fft_sample = Sample::default();
    let mut graph_sample = Sample::default();
    let restore_context = || {
        let rc = unsafe { (cuda.context_current)(context) };
        cleanup.record(rc);
        rc == 0
    };
    if restore_context() {
        fft_sample = fft(&cleanup, &cuda, &fft_lib)?;
        if restore_context() {
            graph_sample = graph(&cleanup, &cuda, context, lcg)?;
        }
    }
    drop(_module);
    drop(_context);
    let (fft, graph) = (fft_sample, graph_sample);
    let teardown = cleanup.0.get();
    let passed = (vram.skipped || vram.sample.ok) && gemm.ok && fft.ok && graph.ok && teardown == 0;
    println!(
        concat!(
            r#"{{"passed":{},"vram_4g_skipped":{},"vram_total_bytes":{},"vram_free_before":{},"vram_free_after":{},"#,
            r#""vram_4g_ok":{},"vram_4g_digest":"0x{:08x}","#,
            r#""gemm2048_ok":{},"gemm2048_digest":"0x{:08x}","#,
            r#""cufft3d_ok":{},"cufft3d_digest":"0x{:08x}","#,
            r#""graph512_ok":{},"graph512_digest":"0x{:08x}","rc_teardown":{}}}"#,
        ),
        passed,
        vram.skipped,
        vram.total,
        vram.free_before,
        vram.free_after,
        vram.sample.ok,
        vram.sample.digest,
        gemm.ok,
        gemm.digest,
        fft.ok,
        fft.digest,
        graph.ok,
        graph.digest,
        teardown,
    );
    Ok(passed)
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("usage: {}", program.to_string_lossy());
        return 2.into();
    }
    match run() {
        Ok(passed) => u8::from(!passed).into(),
        Err(error) => {
            eprintln!("{}", error.message);
            error.exit.into()
        }
    }
}
