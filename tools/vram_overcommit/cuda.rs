// SPDX-License-Identifier: MIT
use super::{probe_library::Library, Allocation, Backend, Options, Staging, Transfer};
use std::{ffi::c_void, ptr::null_mut};

api! {
    Driver {
        init: fn(u32) -> i32 = c"cuInit";
        get: fn(*mut i32, i32) -> i32 = c"cuDeviceGet";
        uuid: fn(*mut [u8; 16], i32) -> i32 = c"cuDeviceGetUuid";
        total: fn(*mut usize, i32) -> i32 = c"cuDeviceTotalMem_v2";
        create: fn(*mut *mut c_void, u32, i32) -> i32 = c"cuCtxCreate_v2";
        pinned: fn(*mut *mut c_void, usize) -> i32 = c"cuMemAllocHost_v2";
        alloc: fn(*mut u64, usize) -> i32 = c"cuMemAlloc_v2";
        upload: fn(u64, *const c_void, usize) -> i32 = c"cuMemcpyHtoD_v2";
        download: fn(*mut c_void, u64, usize) -> i32 = c"cuMemcpyDtoH_v2";
        local: fn(u64, u64, usize) -> i32 = c"cuMemcpyDtoD_v2";
        sync: fn() -> i32 = c"cuCtxSynchronize";
    }
}

pub(super) struct Cuda {
    driver: Driver,
    host: Staging,
}

fn check(rc: i32, what: &str) -> Result<(), String> {
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("{what}: CUDA {rc}"))
    }
}

impl Backend for Cuda {
    type Handle = u64;
    fn open(opts: &Options) -> Result<(Self, String, u64), String> {
        let driver = Driver::load(&Library::open_path(c"libcuda.so.1", false)?)?;
        let (mut dev, mut uuid, mut total) = (0, [0; 16], 0);
        let (mut context, mut ptr) = (null_mut(), null_mut());
        const BLOCKING_SYNC: u32 = 4;
        // SAFETY: the driver has the signatures above. Output storage remains
        // live during each call and the context owns its pinned allocation.
        unsafe {
            check((driver.init)(0), "cuInit")?;
            check((driver.get)(&mut dev, 0), "cuDeviceGet")?;
            check((driver.uuid)(&mut uuid, dev), "cuDeviceGetUuid")?;
            let uuid = opts.identify(uuid)?;
            check((driver.total)(&mut total, dev), "cuDeviceTotalMem")?;
            check(
                (driver.create)(&mut context, BLOCKING_SYNC, dev),
                "cuCtxCreate",
            )?;
            check((driver.pinned)(&mut ptr, opts.chunk), "cuMemAllocHost")?;
            let host = Staging::new(ptr, opts.chunk)?;
            Ok((Self { driver, host }, uuid, total as u64))
        }
    }
    fn staging(&mut self) -> &mut [u8] {
        self.host.bytes()
    }
    fn alloc(&mut self, bytes: usize) -> Result<Allocation<u64>, String> {
        let mut address = 0;
        // SAFETY: this thread still holds the context, with a live output.
        let rc = unsafe { (self.driver.alloc)(&mut address, bytes) };
        if rc == 2 {
            return Ok(Allocation::Refused(rc));
        }
        check(rc, "cuMemAlloc")?;
        Ok(Allocation::Buffer(address))
    }
    fn copy(&mut self, op: Transfer<u64>, bytes: usize) -> Result<(), String> {
        let ptr = self.host.base.as_ptr().cast();
        // SAFETY: the retained allocations cover bytes and GPU work completes
        // before this method returns the staging area to the caller.
        unsafe {
            let rc = match op {
                Transfer::Upload(dst) => (self.driver.upload)(dst, ptr, bytes),
                Transfer::Download(src) => (self.driver.download)(ptr, src, bytes),
                Transfer::Local(src, dst) => (self.driver.local)(dst, src, bytes),
            };
            check(rc, "cuMemcpy")?;
            check((self.driver.sync)(), "cuCtxSynchronize")
        }
    }
}
