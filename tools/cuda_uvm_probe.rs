// SPDX-License-Identifier: MIT
//! CUDA driver API entry points shared by the parity probes.
#![allow(dead_code)]

use std::{
    ffi::{c_char, c_int, c_uint, c_void, CStr},
    fmt,
    ptr::{self, NonNull},
};

pub type Device = c_int;
pub type DevicePtr = u64;
pub type Context = *mut c_void;
pub type Stream = *mut c_void;
pub type Module = *mut c_void;
pub type Function = *mut c_void;
pub type Status = c_int;

pub const ATTACH_GLOBAL: c_uint = 1;
pub const PAGE_BYTES: usize = 4096;
pub const PAGE_COUNT: usize = 64;
pub const THREADS: usize = 256;
pub const TEST_BYTES: usize = PAGE_COUNT * PAGE_BYTES;
pub const EXPECTED_SUM: u32 = (PAGE_COUNT * (PAGE_COUNT + 1) / 2) as u32;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    fn dlclose(handle: *mut c_void) -> c_int;
}

pub struct Library(NonNull<c_void>);

impl Library {
    pub fn open() -> Result<Self, String> {
        Self::open_path(c"libcuda.so.1", true)
            .map_err(|err| format!("dlopen libcuda.so.1 failed: {err}"))
    }

    pub fn open_path(path: &CStr, global: bool) -> Result<Self, String> {
        // Callers keep the handle open while using the CUDA entry points.
        const RTLD_NOW: c_int = 2;
        const RTLD_GLOBAL: c_int = 0x100;
        let flags = RTLD_NOW | if global { RTLD_GLOBAL } else { 0 };
        let handle = unsafe { dlopen(path.as_ptr(), flags) };
        NonNull::new(handle).map(Self).ok_or_else(|| {
            unsafe { CStr::from_ptr(dlerror()) }
                .to_string_lossy()
                .into_owned()
        })
    }

    pub fn symbol(&self, name: &CStr) -> Result<NonNull<c_void>, String> {
        NonNull::new(unsafe { dlsym(self.0.as_ptr(), name.as_ptr()) })
            .ok_or_else(|| format!("missing symbol: {}", name.to_string_lossy()))
    }

    /// All function pointers obtained through this loader must be unused after closing it.
    pub unsafe fn close(self) {
        unsafe { dlclose(self.0.as_ptr()) };
    }
}

macro_rules! entry_points {
    ($name:ident { $($field:ident: fn($($parameter:ty),*) = $symbol:literal;)* }) => {
        pub(crate) struct $name {
            $(pub(crate) $field: unsafe extern "C" fn($($parameter),*) -> Status,)*
        }

        impl $name {
            pub(crate) fn load(library: &Library) -> Result<Self, String> {
                Ok(Self {
                    $($field: {
                        let address = library.symbol($symbol)?;
                        // The CUDA driver API defines the signature paired with this name.
                        unsafe { std::mem::transmute(address.as_ptr()) }
                    },)*
                })
            }
        }
    };
}

#[allow(unused_imports)]
pub(crate) use entry_points;

entry_points! {
    Cuda {
        init: fn(c_uint) = c"cuInit";
        device_get: fn(*mut Device, c_int) = c"cuDeviceGet";
        device_by_pci: fn(*mut Device, *const c_char) = c"cuDeviceGetByPCIBusId";
        context_create: fn(*mut Context, c_uint, Device) = c"cuCtxCreate_v2";
        context_destroy: fn(Context) = c"cuCtxDestroy_v2";
        alloc_managed: fn(*mut DevicePtr, usize, c_uint) = c"cuMemAllocManaged";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        module_load: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        module_unload: fn(Module) = c"cuModuleUnload";
        module_function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        launch: fn(Function, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint,
            Stream, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
    }
}

entry_points! {
    Replay {
        context_sync: fn() = c"cuCtxSynchronize";
    }
}

entry_points! {
    Advice {
        stream_create: fn(*mut Stream, c_uint) = c"cuStreamCreate";
        stream_destroy: fn(Stream) = c"cuStreamDestroy_v2";
        stream_sync: fn(Stream) = c"cuStreamSynchronize";
        advise: fn(DevicePtr, usize, c_int, Device) = c"cuMemAdvise";
        prefetch: fn(DevicePtr, usize, Device, Stream) = c"cuMemPrefetchAsync";
        attribute: fn(*mut c_void, usize, c_int, DevicePtr, usize) = c"cuMemRangeGetAttribute";
        attributes: fn(*mut *mut c_void, *mut usize, *mut c_int, usize, DevicePtr, usize)
            = c"cuMemRangeGetAttributes";
    }
}

#[derive(Debug)]
pub struct Failure {
    call: &'static str,
    status: Status,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "FAIL {}: status={}", self.call, self.status)
    }
}

impl Failure {
    pub fn report(&self) -> u8 {
        eprintln!("{self}");
        println!(
            r#"{{"passed":false,"failed_call":"{}","status":{}}}"#,
            self.call, self.status
        );
        1
    }
}

pub fn check(call: &'static str, status: Status) -> Result<(), Failure> {
    if status == 0 {
        Ok(())
    } else {
        Err(Failure { call, status })
    }
}

impl Cuda {
    pub fn select_device(&self, bdf: &CStr) -> Result<Device, Failure> {
        check("cuInit(0)", unsafe { (self.init)(0) })?;
        let mut device = 0;
        if bdf.is_empty() || unsafe { (self.device_by_pci)(&mut device, bdf.as_ptr()) } != 0 {
            check("cuDeviceGet(&dev, 0)", unsafe {
                (self.device_get)(&mut device, 0)
            })?;
        }
        Ok(device)
    }

    pub fn alloc(&self, bytes: usize) -> Result<DevicePtr, Failure> {
        let mut address = 0;
        check("cuMemAllocManaged", unsafe {
            (self.alloc_managed)(&mut address, bytes, ATTACH_GLOBAL)
        })?;
        Ok(address)
    }

    pub fn function(&self, ptx: &CStr, name: &CStr) -> Result<(Module, Function), Failure> {
        let mut module = ptr::null_mut();
        let mut function = ptr::null_mut();
        check("cuModuleLoadData", unsafe {
            (self.module_load)(&mut module, ptx.as_ptr().cast())
        })?;
        check("cuModuleGetFunction", unsafe {
            (self.module_function)(&mut function, module, name.as_ptr())
        })?;
        Ok((module, function))
    }

    pub fn launch_pages(
        &self,
        function: Function,
        stream: Stream,
        args: &mut [*mut c_void],
    ) -> Result<(), Failure> {
        check("cuLaunchKernel", unsafe {
            (self.launch)(
                function,
                PAGE_COUNT as u32,
                1,
                1,
                THREADS as u32,
                1,
                1,
                0,
                stream,
                args.as_mut_ptr(),
                ptr::null_mut(),
            )
        })
    }
}

pub fn argument<T>(value: &mut T) -> *mut c_void {
    ptr::from_mut(value).cast()
}

pub fn word(address: DevicePtr) -> *mut u32 {
    ptr::with_exposed_provenance_mut(address as usize)
}

fn touched_words() -> impl Iterator<Item = (usize, u32)> {
    (0..PAGE_COUNT).flat_map(|page| {
        let start = page * (PAGE_BYTES / size_of::<u32>());
        (start..start + THREADS).map(move |index| (index, page as u32))
    })
}

/// The caller has synchronized access to the live CUDA allocation.
pub unsafe fn update_pages(address: DevicePtr, update: impl Fn(usize, *mut u32) -> u32) {
    let base = word(address);
    for (index, _) in touched_words() {
        let pointer = unsafe { base.add(index) };
        unsafe { pointer.write_volatile(update(index, pointer)) };
    }
}

pub fn digest_word(digest: u32, value: u32) -> u32 {
    (digest ^ value).wrapping_mul(16777619)
}

/// The caller has synchronized access to the live CUDA allocation.
pub unsafe fn verify_pages(address: DevicePtr, expected: impl Fn(u32, u32) -> u32) -> (u32, u32) {
    let mut mismatches = 0;
    let mut digest = 2166136261;
    let base = word(address);
    for (index, page) in touched_words() {
        let actual = unsafe { base.add(index).read_volatile() };
        mismatches += u32::from(actual != expected(index as u32, page));
        digest = digest_word(digest, actual);
    }
    (mismatches, digest)
}
