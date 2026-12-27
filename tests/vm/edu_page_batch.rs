// SPDX-License-Identifier: MIT

//! EDU-only controls for comparing RAM mapping modes and forcing a failure
//! after eight successful page insertions. No allocation pointers survive a call.

use core::{
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
};
#[allow(unused_imports)]
use kernel::sync::Mutex;
use kernel::{bindings as b, ffi::c_char, module_param::KernelParam, prelude::*};

#[path = "page_ref.rs"]
mod page_ref;

static ENABLED: AtomicBool = AtomicBool::new(true);
static FAIL: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn set(value: *const c_char, param: *const b::kernel_param) -> i32 {
    let mut n = 0;
    // SAFETY: Linux provides a terminated parameter string and a descriptor
    // installed below. Its argument points to the selected static AtomicBool.
    unsafe {
        let rc = b::kstrtoint(value, 10, &mut n);
        if rc != 0 {
            return rc;
        }
        if !matches!(n, 0 | 1) {
            return -(b::EINVAL as i32);
        }
        (*(*param).__bindgen_anon_1.arg.cast::<AtomicBool>()).store(n != 0, Ordering::Release);
    }
    0
}

unsafe extern "C" fn get(out: *mut c_char, param: *const b::kernel_param) -> i32 {
    // SAFETY: Linux supplies a page-sized buffer. Both descriptors point to
    // static AtomicBool storage, also used by the mmap callback.
    unsafe {
        let value = (*(*param).__bindgen_anon_1.arg.cast::<AtomicBool>()).load(Ordering::Acquire);
        let text = if value { b"1\n\0" } else { b"0\n\0" };
        out.cast::<u8>()
            .copy_from_nonoverlapping(text.as_ptr(), text.len());
    }
    2
}

static OPS: b::kernel_param_ops = b::kernel_param_ops {
    flags: 0,
    set: Some(set),
    get: Some(get),
    free: None,
};

macro_rules! param {
    ($name:literal, $slot:ident, $flag:ident) => {
        #[used(compiler)]
        #[link_section = "__param"]
        static $slot: KernelParam = KernelParam::new(b::kernel_param {
            name: $name.as_ptr().cast(),
            mod_: &raw mut b::__this_module,
            ops: &OPS,
            perm: 0o600,
            level: -1,
            flags: 0,
            __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
                arg: (&raw const $flag).cast_mut().cast(),
            },
        });
    };
}

param!(c"rmapi_guest_batch_pages", MODE_PARAM, ENABLED);
param!(c"rmapi_guest_batch_fail", FAIL_PARAM, FAIL);

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

const PREFIX: usize = 8;
struct Retry {
    owner: u64,
    index: u64,
    refs: [i32; PREFIX],
}

kernel::sync::global_lock! {
    // SAFETY: initialized before publishing the RMAPI file operations.
    unsafe(uninit) static RETRY: Mutex<Option<Retry>> = None;
}

/// # Safety
/// Called once during module initialization before mmap is possible.
pub(crate) unsafe fn init() {
    // SAFETY: serialized module initialization.
    unsafe { RETRY.init() };
}

unsafe fn counts(first: *mut *mut b::page) -> Option<[i32; PREFIX]> {
    let mut refs = [0; PREFIX];
    for (i, count) in refs.iter_mut().enumerate() {
        // SAFETY: the mmap caller retains the entire pinned allocation,
        // including all eight pages and their compound heads.
        unsafe {
            let head = page_ref::compound_head(first.add(i).read());
            *count = page_ref::folio_refcount(head)?.load(Ordering::Relaxed);
        }
    }
    Some(refs)
}

/// Return true to fail this mmap. Linux then unwinds any inserted prefix.
///
/// # Safety
/// The caller owns the unpublished VMA and holds an allocation reference
/// spanning the page pointer array throughout this function.
pub(crate) unsafe fn fail_mapping(
    owner: u64,
    index: u64,
    vma: *mut b::vm_area_struct,
    start: usize,
    first: *mut *mut b::page,
    pages: usize,
) -> bool {
    if pages < PREFIX {
        return false;
    }
    let mut pending = RETRY.lock();
    if FAIL.swap(false, Ordering::AcqRel) {
        if pending.is_some() {
            pr_err!("NV_RS_VM_FAIL batch retry not consumed\n");
            return true;
        }
        // SAFETY: the range includes at least PREFIX resident pages.
        let Some(refs) = (unsafe { counts(first) }) else {
            pr_err!("NV_RS_VM_FAIL invalid batch page type\n");
            return true;
        };
        let mut remaining = PREFIX as _;
        // SAFETY: only insert the checked prefix in the current VMA.
        let rc = unsafe { b::vm_insert_pages(vma, start, first, &mut remaining) };
        if rc != 0 || remaining != 0 {
            pr_err!("NV_RS_VM_FAIL batch prefix insertion\n");
        } else {
            *pending = Some(Retry { owner, index, refs });
            pr_info!("NV_RS_VM_BATCH_PARTIAL_FAIL\n");
        }
        return true;
    }
    if pending
        .as_ref()
        .is_some_and(|r| (r.owner, r.index) == (owner, index))
    {
        let retry = pending.take();
        // SAFETY: freshly read the pages retained by this mmap. The saved
        // snapshot contains only integer keys and counts.
        if unsafe { counts(first) } != retry.map(|r| r.refs) {
            pr_err!("NV_RS_VM_FAIL batch prefix reference leak\n");
            return true;
        }
        pr_info!("NV_RS_VM_BATCH_REFS_RESTORED\n");
    }
    false
}
