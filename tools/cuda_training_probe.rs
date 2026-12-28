// SPDX-License-Identifier: MIT
//! Common host-side CUDA training APIs and mixed-precision GEMM dispatch.

use crate::cuda_uvm_probe::{
    compute_capability, entry_points, Device, DevicePtr, Function, GetAttribute, Library, Status,
    Stream,
};
use std::{
    ffi::{c_char, c_void, CStr},
    fmt, ptr,
};

type BlasHandle = *mut c_void;
type Generator = *mut c_void;
type Program = *mut c_void;

entry_points! {
    Blas {
        create: fn(*mut BlasHandle) = c"cublasCreate_v2";
        destroy: fn(BlasHandle) = c"cublasDestroy_v2";
        set_stream: fn(BlasHandle, Stream) = c"cublasSetStream_v2";
    }
}

entry_points! {
    Compiler {
        version: fn(*mut i32, *mut i32) = c"nvrtcVersion";
        create: fn(*mut Program, *const c_char, *const c_char, i32, *const *const c_char, *const *const c_char) = c"nvrtcCreateProgram";
        compile: fn(Program, i32, *const *const c_char) = c"nvrtcCompileProgram";
        log_size: fn(Program, *mut usize) = c"nvrtcGetProgramLogSize";
        log: fn(Program, *mut c_char) = c"nvrtcGetProgramLog";
        ptx_size: fn(Program, *mut usize) = c"nvrtcGetPTXSize";
        ptx: fn(Program, *mut c_char) = c"nvrtcGetPTX";
        destroy: fn(*mut Program) = c"nvrtcDestroyProgram";
    }
}

entry_points! {
    Random {
        create: fn(*mut Generator, i32) = c"curandCreateGenerator";
        seed: fn(Generator, u64) = c"curandSetPseudoRandomGeneratorSeed";
        normal: fn(Generator, *mut f32, usize, f32, f32) = c"curandGenerateNormal";
        destroy: fn(Generator) = c"curandDestroyGenerator";
    }
}

entry_points! {
    Launch {
        kernel: fn(Function, u32, u32, u32, u32, u32, u32, u32, Stream,
            *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
    }
}

entry_points! {
    Matmul {
        gemm: fn(BlasHandle, i32, i32, i32, i32, i32,
            *const c_void, *const c_void, i32, i32, *const c_void, i32, i32,
            *const c_void, *mut c_void, i32, i32, i32, i32) = c"cublasGemmEx";
    }
}

const FP32: i32 = 0;
const FP16: i32 = 2;
const BLAS_OP_N: i32 = 0;
const BLAS_OP_T: i32 = 1;
const BLAS_FAST_FP16: i32 = 74;
const BLAS_TENSOR_OP: i32 = 99;

#[track_caller]
pub fn check(rc: Status, domain: &str, step: &str) {
    if rc != 0 {
        let at = std::panic::Location::caller();
        let step = step.split_whitespace().collect::<Vec<_>>().join(" ");
        eprintln!("{domain} error {rc} at {}:{}: {step}", at.file(), at.line());
        std::process::exit(1);
    }
}

macro_rules! cu {
    ($operation:expr) => {
        $crate::cuda_training_probe::check($operation, "CUDA", stringify!($operation))
    };
}

macro_rules! lib {
    ($operation:expr) => {
        $crate::cuda_training_probe::check($operation, "Library", stringify!($operation))
    };
}

pub fn malloc<T: Clone>(elems: usize, fill: T) -> Vec<T> {
    let mut buffer = Vec::new();
    if buffer.try_reserve_exact(elems).is_err() {
        eprintln!("malloc({}) failed", elems.saturating_mul(size_of::<T>()));
        std::process::exit(2);
    }
    buffer.resize(elems, fill);
    buffer
}

pub(crate) use {cu, lib};

pub struct Compute<'a> {
    pub launch: &'a Launch,
    pub blas: &'a Matmul,
    pub stream: Stream,
    pub handle: BlasHandle,
}

impl Compute<'_> {
    pub fn launch(&self, fn_: Function, blocks: u32, threads: u32, args: &mut [*mut c_void]) {
        unsafe {
            cu!((self.launch.kernel)(
                fn_,
                blocks,
                1,
                1,
                threads,
                1,
                1,
                0,
                self.stream,
                args.as_mut_ptr(),
                ptr::null_mut()
            ))
        };
    }

    pub fn launch_1d(&self, fn_: Function, count: i32, args: &mut [*mut c_void]) {
        self.launch(fn_, (count as u32).div_ceil(256), 256, args);
    }

    fn gemm(
        &self,
        [trans_a, trans_b]: [i32; 2],
        [m, n, k]: [i32; 3],
        [a, b, c]: [DevicePtr; 3],
        [lda, ldb, ldc]: [i32; 3],
    ) {
        let (alpha, beta) = (1.0f32, 0.0f32);
        unsafe {
            lib!((self.blas.gemm)(
                self.handle,
                trans_a,
                trans_b,
                m,
                n,
                k,
                ptr::from_ref(&alpha).cast(),
                device_const(a),
                FP16,
                lda,
                device_const(b),
                FP16,
                ldb,
                ptr::from_ref(&beta).cast(),
                device_mut(c),
                FP32,
                ldc,
                BLAS_FAST_FP16,
                BLAS_TENSOR_OP
            ));
        }
    }

    pub fn gemm_forward(&self, a: DevicePtr, b: DevicePtr, c: DevicePtr, m: i32, n: i32, k: i32) {
        self.gemm([BLAS_OP_N, BLAS_OP_N], [n, m, k], [b, a, c], [n, k, n]);
    }

    pub fn gemm_weight_gradient(
        &self,
        a: DevicePtr,
        dc: DevicePtr,
        dw: DevicePtr,
        m: i32,
        n: i32,
        k: i32,
    ) {
        self.gemm([BLAS_OP_N, BLAS_OP_T], [n, k, m], [dc, a, dw], [n, k, n]);
    }

    pub fn gemm_activation_gradient(
        &self,
        dc: DevicePtr,
        b: DevicePtr,
        da: DevicePtr,
        m: i32,
        n: i32,
        k: i32,
    ) {
        self.gemm([BLAS_OP_T, BLAS_OP_N], [k, m, n], [b, dc, da], [n, n, k]);
    }
}

pub fn device_mut<T>(address: DevicePtr) -> *mut T {
    ptr::without_provenance_mut(address as usize)
}

fn device_const<T>(address: DevicePtr) -> *const T {
    ptr::without_provenance(address as usize)
}

pub fn compile_kernels(
    compiler: &Compiler,
    source: &CStr,
    name: &CStr,
    get: GetAttribute,
    devices: impl IntoIterator<Item = Device>,
) -> Option<Vec<u8>> {
    let (mut major, mut minor) = (0, 0);
    // SAFETY: NVRTC writes one integer to each output.
    unsafe { lib!((compiler.version)(&mut major, &mut minor)) };
    // NVRTC 13 dropped the Volta target. All workers load the same PTX,
    // so a pre-Volta worker limits the architecture for the entire ring.
    let mut target = if major >= 13 { 75 } else { 70 };
    for device in devices {
        let (major, minor) = compute_capability(get, device).unwrap_or_else(|rc| {
            check(rc, "CUDA", "cuDeviceGetAttribute(compute capability)");
            unreachable!()
        });
        if major < 7 {
            target = target.min(major * 10 + minor);
        }
    }
    let arch = std::ffi::CString::new(format!("--gpu-architecture=compute_{target}"))
        .expect("decimal architecture contains no NUL");
    let mut program = ptr::null_mut();
    let opts = [arch.as_ptr()];
    unsafe {
        lib!((compiler.create)(
            &mut program,
            source.as_ptr(),
            name.as_ptr(),
            0,
            ptr::null(),
            ptr::null()
        ));
        let rc = (compiler.compile)(program, opts.len() as i32, opts.as_ptr());
        if rc != 0 {
            eprintln!("NVRTC compile failed ({rc})");
            let mut size = 0;
            let mut log = Vec::<u8>::new();
            if (compiler.log_size)(program, &mut size) == 0
                && size != 0
                && log.try_reserve_exact(size).is_ok()
            {
                log.resize(size, 0);
                if (compiler.log)(program, log.as_mut_ptr().cast()) == 0 {
                    let text = log.strip_suffix(&[0]).unwrap_or(&log);
                    eprintln!("{}", String::from_utf8_lossy(text));
                }
            }
            (compiler.destroy)(&mut program);
            return None;
        }
        let mut size = 0;
        lib!((compiler.ptx_size)(program, &mut size));
        let mut ptx = malloc(size.saturating_add(1), 0u8);
        lib!((compiler.ptx)(program, ptx.as_mut_ptr().cast()));
        ptx[size] = 0;
        lib!((compiler.destroy)(&mut program));
        Some(ptx)
    }
}

/// Preserve the earliest failure while still releasing independent resources.
#[derive(Default)]
pub struct Teardown(pub Status);

impl Teardown {
    pub fn record(&mut self, rc: Status, operation: &str) -> bool {
        if rc != 0 {
            eprintln!("Teardown error {rc} in {operation}");
            if self.0 == 0 {
                self.0 = rc;
            }
        }
        rc == 0
    }
}

pub struct Loss(pub f32);

impl fmt::Display for Loss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.0.is_finite() {
            f.write_str("null")
        } else {
            write!(f, "{:.6}", self.0)
        }
    }
}

pub fn library(name: &CStr) -> Library {
    Library::cuda_runtime(name).unwrap_or_else(|error| {
        eprintln!("dlopen {} failed: {error}", name.to_string_lossy());
        std::process::exit(2);
    })
}

pub fn symbols<T>(result: Result<T, String>) -> T {
    unsafe extern "C" {
        fn dlerror() -> *const c_char;
    }
    result.unwrap_or_else(|error| {
        let detail = unsafe { dlerror() };
        if let (Some(name), false) = (error.strip_prefix("missing symbol: "), detail.is_null()) {
            let detail = unsafe { CStr::from_ptr(detail) }.to_string_lossy();
            eprintln!("dlsym({name}) failed: {detail}");
        } else {
            eprintln!("{error}");
        }
        std::process::exit(2);
    })
}
