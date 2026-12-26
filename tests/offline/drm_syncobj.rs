// SPDX-License-Identifier: MIT
#![allow(dead_code, non_camel_case_types, unused_unsafe)]
use policy::{EINVAL, ENOENT, ENOMEM, EOPNOTSUPP};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::{
    mem::{self, offset_of},
    ptr,
};

static FAILURE: AtomicI32 = AtomicI32::new(0);
static LIVE: AtomicI32 = AtomicI32::new(0);
static POINT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn fail(i: i32) -> bool {
    FAILURE.load(SeqCst) == i
}
fn acquire<T>(value: T) -> *mut T {
    LIVE.fetch_add(1, SeqCst);
    Box::into_raw(Box::new(value))
}
unsafe fn release<T>(raw: *mut T) {
    LIVE.fetch_sub(1, SeqCst);
    unsafe { drop(Box::from_raw(raw)) };
}
const FENCE_CTX: u32 = 1;
struct Gem {
    kind: u32,
}
struct GemRef(*mut Gem);
impl GemRef {
    fn lookup(_: *mut b::drm_file, handle: u32) -> Result<Self, i32> {
        if handle == 0 {
            Err(ENOENT)
        } else {
            Ok(Self(acquire(Gem { kind: handle })))
        }
    }
}
impl Drop for GemRef {
    fn drop(&mut self) {
        unsafe { release(self.0) }
    }
}
mod b {
    use super::*;
    pub type drm_file = ();
    pub type dma_fence = u64;
    pub const GFP_KERNEL: u32 = 1;
    pub const O_CLOEXEC: u32 = 2;
    pub fn __kmalloc_noprof(size: usize, _: u32) -> *mut u8 {
        assert_eq!(size, 1);
        if fail(1) {
            ptr::null_mut()
        } else {
            acquire(0)
        }
    }
    pub unsafe fn kfree(p: *mut u8) {
        unsafe { release(p) }
    }
    pub fn refcount_dec_and_test(_: *mut u32) -> bool {
        true
    }
    pub fn dma_fence_get_stub() -> *mut u64 {
        acquire(0)
    }
    pub fn get_unused_fd_flags(flags: u32) -> i32 {
        assert_eq!(flags, O_CLOEXEC);
        if fail(4) {
            return -24;
        }
        LIVE.fetch_add(1, SeqCst);
        8
    }
    pub fn put_unused_fd(fd: u32) {
        assert_eq!(fd, 8);
        LIVE.fetch_sub(1, SeqCst);
    }
    pub unsafe fn fd_install(fd: u32, file: u32) {
        assert_eq!(file, 19);
        put_unused_fd(fd);
    }
}
mod d {
    use super::*;
    pub type dma_fence_chain = u8;
    pub struct Kref {
        pub refcount: u32,
    }
    #[repr(C)]
    pub struct drm_syncobj {
        pub refcount: Kref,
    }
    pub fn drm_syncobj_find(_: *mut (), handle: u32) -> *mut drm_syncobj {
        if handle == 0 {
            ptr::null_mut()
        } else {
            acquire(drm_syncobj {
                refcount: Kref { refcount: 1 },
            })
        }
    }
    pub unsafe fn drm_syncobj_free(k: *mut Kref) {
        unsafe { release(k.cast::<drm_syncobj>()) }
    }
    pub unsafe fn drm_syncobj_add_point(_: *mut drm_syncobj, c: *mut u8, f: *mut u64, p: u64) {
        unsafe {
            assert_eq!(*f, 1 << 45);
            release(c);
        }
        POINT.store(p, SeqCst);
    }
    pub unsafe fn drm_syncobj_find_fence(
        _: *mut (),
        h: u32,
        p: u64,
        flags: u64,
        f: *mut *mut u64,
    ) -> i32 {
        assert_eq!((h, p, flags), (2, 9, 0));
        if fail(3) {
            return EINVAL;
        }
        if !fail(6) {
            unsafe { *f = acquire(9) }
        }
        0
    }
    pub struct Sync {
        pub file: u32,
    }
    static FILE: Sync = Sync { file: 19 };
    pub unsafe fn sync_file_create(f: *mut u64) -> *const Sync {
        unsafe { assert_eq!(*f, if fail(6) { 0 } else { 9 }) }
        if fail(5) {
            ptr::null()
        } else {
            &FILE
        }
    }
}
mod fence {
    use super::*;
    pub const MAX_TIMEOUT_MS: u32 = 5000;
    pub fn create_semsurf_fence(_: *mut Gem, value: u64, ms: u32) -> *mut u64 {
        assert_eq!(ms, 5000);
        if fail(2) {
            (-11isize) as *mut u64
        } else {
            acquire(value)
        }
    }
    pub unsafe fn put_base(f: *mut u64) {
        unsafe { release(f) }
    }
}
fn main() {
    let file = &mut ();
    for (failure, ctx, h, enabled, expected) in [
        (0, 0, 0, false, EOPNOTSUPP),
        (0, 0, 0, true, EINVAL),
        (0, 3, 2, true, EINVAL),
        (0, 1, 0, true, ENOENT),
        (1, 1, 2, true, ENOMEM),
        (2, 1, 2, true, -11),
        (0, 1, 2, true, 0),
    ] {
        FAILURE.store(failure, SeqCst);
        for point in [0, 1 << 55] {
            POINT.store(3, SeqCst);
            let p = ExportPoint {
                fence_context_handle: ctx,
                syncobj_handle: h,
                wait_value: 1 << 45,
                syncobj_point: point,
            };
            assert_eq!(
                unsafe { export_point(file, &p, enabled) }.unwrap_or_else(|e| e),
                expected
            );
            assert_eq!(POINT.load(SeqCst), if expected == 0 { point } else { 3 });
            assert_eq!(LIVE.load(SeqCst), 0);
        }
    }
    for (failure, h, enabled, expected) in [
        (0, 0, false, EOPNOTSUPP),
        (0, 0, true, ENOENT),
        (3, 2, true, EINVAL),
        (4, 2, true, -24),
        (5, 2, true, ENOMEM),
        (6, 2, true, 0),
        (0, 2, true, 0),
    ] {
        FAILURE.store(failure, SeqCst);
        let mut p = SyncFd {
            syncobj_handle: h,
            fd: -1,
            syncobj_point: 9,
        };
        assert_eq!(
            unsafe { get_syncfd(file, &mut p, enabled) }.unwrap_or_else(|e| e),
            expected
        );
        assert_eq!(p.fd, if expected == 0 { 8 } else { -1 });
        assert_eq!(LIVE.load(SeqCst), 0);
    }
}
