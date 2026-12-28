// SPDX-License-Identifier: MIT
//! CUDA context, transfer and reporting helpers for the stress tests.
#![allow(dead_code)]

pub(crate) use crate::cuda_uvm_probe::entry_points;
pub use crate::cuda_uvm_probe::{
    argument, Context, Device, DevicePtr, Function, Library, Module, Status, Stream,
};
use std::{
    env,
    ffi::{c_char, c_void, CStr},
    process::ExitCode,
    ptr,
};

pub type Event = *mut c_void;
pub const HASH_OFFSET: u64 = 14695981039346656037;

entry_points! {
    Runtime {
        init: fn(u32) = c"cuInit";
        device_count: fn(*mut i32) = c"cuDeviceGetCount";
        device_get: fn(*mut Device, i32) = c"cuDeviceGet";
        context_create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        context_destroy: fn(Context) = c"cuCtxDestroy_v2";
        context_current: fn(Context) = c"cuCtxSetCurrent";
        context_sync: fn() = c"cuCtxSynchronize";
        module_load: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        module_unload: fn(Module) = c"cuModuleUnload";
        module_function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        alloc: fn(*mut DevicePtr, usize) = c"cuMemAlloc_v2";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        upload: fn(DevicePtr, *const c_void, usize) = c"cuMemcpyHtoD_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        launch: fn(Function, u32, u32, u32, u32, u32, u32, u32,
            Stream, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
    }
}

entry_points! {
    Managed {
        alloc: fn(*mut DevicePtr, usize, u32) = c"cuMemAllocManaged";
    }
}

entry_points! {
    Events {
        stream_create: fn(*mut Stream, u32) = c"cuStreamCreate";
        stream_destroy: fn(Stream) = c"cuStreamDestroy_v2";
        stream_sync: fn(Stream) = c"cuStreamSynchronize";
        create: fn(*mut Event, u32) = c"cuEventCreate";
        destroy: fn(Event) = c"cuEventDestroy_v2";
        record: fn(Event, Stream) = c"cuEventRecord";
        sync: fn(Event) = c"cuEventSynchronize";
    }
}

#[derive(Debug)]
pub enum Failure {
    Cuda { step: &'static str, status: Status },
    Verify { step: &'static str, message: String },
    Host { message: &'static str, exit: u8 },
}

impl Failure {
    pub fn report(self) -> ExitCode {
        match self {
            Self::Cuda { step, status } => {
                eprintln!("FAIL {step}: CUresult={status}");
                println!(r#"{{"passed":false,"failed_step":"{step}","cu_result":{status}}}"#);
                1.into()
            }
            Self::Verify { step, message } => {
                eprintln!("{message}");
                println!(r#"{{"passed":false,"failed_step":"{step}"}}"#);
                1.into()
            }
            Self::Host { message, exit } => {
                eprintln!("{message}");
                exit.into()
            }
        }
    }
}

pub fn check(step: &'static str, status: Status) -> Result<(), Failure> {
    if status == 0 {
        Ok(())
    } else {
        Err(Failure::Cuda { step, status })
    }
}

pub fn open_library(fallback: bool) -> Result<Library, String> {
    Library::open_path(c"libcuda.so.1", false)
        .or_else(|error| {
            if fallback {
                Library::open_path(c"libcuda.so", false)
            } else {
                Err(error)
            }
        })
        .map_err(|error| {
            let name = if fallback { "libcuda" } else { "libcuda.so.1" };
            format!("dlopen {name} failed: {error}")
        })
}

pub fn report_loader_error(error: String) -> ExitCode {
    eprintln!(
        "{}",
        error.replacen("missing symbol: ", "missing symbol ", 1)
    );
    2.into()
}

pub fn scale_main<T, R: std::process::Termination>(
    load: impl FnOnce(&Library) -> Result<T, String>,
    run: impl FnOnce(T) -> Result<R, Failure>,
) -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("usage: {}", program.to_string_lossy());
        return 2.into();
    }
    let library = match open_library(true) {
        Ok(library) => library,
        Err(error) => return report_loader_error(error),
    };
    let result = match load(&library) {
        Ok(api) => match run(api) {
            Ok(result) => result.report(),
            Err(error) => error.report(),
        },
        Err(error) => report_loader_error(error),
    };
    // The API and its function pointers are no longer in use.
    unsafe { library.close() };
    result
}

pub fn device_count(runtime: &Runtime) -> Result<usize, Failure> {
    check("cuInit", unsafe { (runtime.init)(0) })?;
    let mut count = 0;
    check("cuDeviceGetCount", unsafe {
        (runtime.device_count)(&mut count)
    })?;
    if count <= 0 {
        return Err(Failure::Host {
            message: "No CUDA GPUs found",
            exit: 1,
        });
    }
    Ok(count as usize)
}

pub fn device(runtime: &Runtime, ordinal: usize) -> Result<Device, Failure> {
    let mut device = 0;
    check("cuDeviceGet", unsafe {
        (runtime.device_get)(&mut device, ordinal as i32)
    })?;
    Ok(device)
}

#[derive(Default)]
pub struct Kernel {
    pub context: Context,
    pub module: Module,
    pub function: Function,
}

impl Kernel {
    pub fn open(
        runtime: &Runtime,
        device: Device,
        ptx: &CStr,
        function: &CStr,
        steps: [&'static str; 3],
    ) -> Result<Self, Failure> {
        let mut kernel = Self::default();
        check(steps[0], unsafe {
            (runtime.context_create)(&mut kernel.context, 0, device)
        })?;
        check(steps[1], unsafe {
            (runtime.module_load)(&mut kernel.module, ptx.as_ptr().cast())
        })?;
        check(steps[2], unsafe {
            (runtime.module_function)(&mut kernel.function, kernel.module, function.as_ptr())
        })?;
        Ok(kernel)
    }

    pub fn close(self, runtime: &Runtime, steps: [&'static str; 2]) -> Result<(), Failure> {
        check(steps[0], unsafe { (runtime.module_unload)(self.module) })?;
        check(steps[1], unsafe { (runtime.context_destroy)(self.context) })
    }
}

impl Runtime {
    pub fn set_current(&self, context: Context, step: &'static str) -> Result<(), Failure> {
        check(step, unsafe { (self.context_current)(context) })
    }

    pub fn allocate(&self, bytes: usize, step: &'static str) -> Result<DevicePtr, Failure> {
        let mut address = 0;
        check(step, unsafe { (self.alloc)(&mut address, bytes) })?;
        Ok(address)
    }

    pub fn upload_words(
        &self,
        address: DevicePtr,
        words: &[u32],
        step: &'static str,
    ) -> Result<(), Failure> {
        check(step, unsafe {
            (self.upload)(address, words.as_ptr().cast(), size_of_val(words))
        })
    }

    pub fn download_words(
        &self,
        words: &mut [u32],
        address: DevicePtr,
        step: &'static str,
    ) -> Result<(), Failure> {
        check(step, unsafe {
            (self.download)(words.as_mut_ptr().cast(), address, size_of_val(words))
        })
    }

    pub fn launch_1d(
        &self,
        function: Function,
        words: u32,
        stream: Stream,
        arguments: &mut [*mut c_void],
    ) -> Status {
        unsafe {
            (self.launch)(
                function,
                words.div_ceil(256),
                1,
                1,
                256,
                1,
                1,
                0,
                stream,
                arguments.as_mut_ptr(),
                ptr::null_mut(),
            )
        }
    }
}

pub fn hash_bytes(hash: u64, bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
    })
}

pub fn hash_ends(hash: u64, words: &[u32]) -> u64 {
    hash_bytes(
        hash,
        words[0]
            .to_le_bytes()
            .into_iter()
            .chain(words[words.len() - 1].to_le_bytes()),
    )
}
