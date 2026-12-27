// SPDX-License-Identifier: MIT
// Fake CUDA loader for the host-only parity probes. Compiled into a temporary
// copy of cuda_uvm_probe in place of its dynamic library and symbol bindings.

pub struct Library;
impl Library {
    pub fn open_path(_: &CStr, _: bool) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn cuda_runtime(_: &CStr) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn open() -> Result<Self, String> {
        Ok(Self)
    }

    pub unsafe fn close(self) {}
}

pub(crate) fn capability(device: Device) -> i32 {
    let key = if std::env::var_os("CC0").is_some() {
        // Non-ordinal handles catch accidental queries by device index.
        match device {
            40 => "CC0",
            41 => "CC1",
            _ => return 99,
        }
    } else if device
        == if std::env::var_os("BY_BDF").is_some() {
            7
        } else {
            40
        }
    {
        "CC_UNDER_TEST"
    } else {
        return 99;
    };
    std::env::var(key).unwrap().parse().unwrap()
}

pub(crate) fn log_ptx(ptx: &CStr) -> i32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static LOADS: AtomicU32 = AtomicU32::new(0);
    let target = ptx
        .to_str()
        .unwrap()
        .lines()
        .find(|line| line.starts_with(".target "));
    eprintln!("arch:{}", target.unwrap_or("none"));
    if LOADS.fetch_add(1, Ordering::Relaxed) == 0 {
        0
    } else {
        218
    }
}

macro_rules! mock {
    (@select c"cuDeviceGetCount", $_:ident) => {
        |out| { unsafe { *out = 2 }; 0 }
    };
    (@select c"cuDeviceGet", $_:ident) => {
        |out, ordinal| { unsafe { *out = 40 + ordinal }; 0 }
    };
    (@select c"cuDeviceGetByPCIBusId", $_:ident) => {
        |out, _| { unsafe { *out = 7 }; 0 }
    };
    (@select c"cuDeviceGetUuid", $_:ident) => {
        |out, dev| { unsafe { *out = [dev as u8; 16] }; 0 }
    };
    (@select c"cuDeviceTotalMem_v2", $_:ident) => {
        |out, _| { unsafe { *out = 1 }; 0 }
    };
    (@select c"cuDeviceGetAttribute", $_:ident) => {
        |out, attr, dev| {
            let cc = $crate::cuda_uvm_probe::capability(dev);
            unsafe { *out = match attr { 75 => cc / 10, 76 => cc % 10, _ => 0 } };
            0
        }
    };
    (@select c"cuMemAllocManaged", $_:ident) => {
        |out, bytes, _| {
            let words = vec![0u32; bytes.div_ceil(4)].into_boxed_slice();
            unsafe { *out = Box::leak(words).as_mut_ptr() as u64 };
            0
        }
    };
    (@select c"cuModuleLoadData", $_:ident) => {
        |_, image| {
            // SAFETY: these parity tools load only NUL-terminated inline PTX.
            $crate::cuda_uvm_probe::log_ptx(unsafe { std::ffi::CStr::from_ptr(image.cast()) })
        }
    };
    (@select c"nvrtcVersion", $_:ident) => {
        |major, minor| {
            let version = std::env::var("NVRTC").unwrap();
            let release = version.strip_prefix("libnvrtc.so.").unwrap();
            unsafe {
                *major = release.split('.').next().unwrap().parse().unwrap();
                *minor = 0;
            }
            0
        }
    };
    (@select c"nvrtcCompileProgram", $_:ident) => {
        |_, count, options| {
            for i in 0..count as usize {
                // SAFETY: the probe passes count live NUL-terminated options.
                let option = unsafe { std::ffi::CStr::from_ptr(*options.add(i)) };
                eprintln!("arch:{}", option.to_str().unwrap());
            }
            6
        }
    };
    ($symbol:tt; $($ty:ty),*) => {{
        #[allow(unused)]
        fn noop($(_: $ty),*) -> i32 { 0 }
        $crate::cuda_uvm_probe::mock!(@select $symbol, noop)
    }};
    (@select $_:tt, $noop:ident) => { $noop };
}
pub(crate) use mock;

macro_rules! entry_points {
    ($name:ident { $($field:ident: fn($($parameter:ty),*) = $symbol:tt;)* }) => {
        pub(crate) struct $name {
            $(pub(crate) $field: unsafe fn($($parameter),*) -> Status,)*
        }
        impl $name {
            pub(crate) fn load(_: &Library) -> Result<Self, String> {
                Ok(Self {
                    $($field: $crate::cuda_uvm_probe::mock!($symbol; $($parameter),*),)*
                })
            }
        }
    };
}
