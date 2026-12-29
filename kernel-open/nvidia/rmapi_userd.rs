// SPDX-License-Identifier: MIT

//! Pascal USERD aperture admission, lifetime and revocation.

use core::{ffi::c_void, mem, ptr};
use kernel::bindings as b;

use super::{
    gpu_node, nv_rs_rmapi_gpu_operations, nv_rs_rmapi_userd_lock,
    rmapi_device_state::DeviceLock, FileContext, FileRef, MAX_GPUS,
};

const INVALID_ARGUMENT: u32 = 0x1f;
const PAGE_SIZE: usize = 1 << b::PAGE_SHIFT;
const PAGE_MASK: u64 = PAGE_SIZE as u64 - 1;
const USERD_START: u64 = 0x200000;
const USERD_CHANNEL_BYTES: u64 = 0x200;
const USERD_LINK_OFFSET: usize = mem::offset_of!(FileContext, userd_link);

#[cfg(target_pointer_width = "64")]
const COOKIE_LIMIT: usize = ((i64::MAX as u64 >> b::PAGE_SHIFT) as usize) - 1;
#[cfg(target_pointer_width = "32")]
const COOKIE_LIMIT: usize = usize::MAX - 1;

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_userd_revoke_lock: b::mutex;
    static mut nv_rs_rmapi_alloc_lock: b::mutex;
    fn nv_rs_gpu_slot_validate_bar1(
        minor: u32, generation: u32, base: u64, size: u64, offset: u64,
        phys: *mut u64, user: *mut u64,
    ) -> bool;
    fn nv_rs_file_map_insert_io(owner: u64, phys: u64, bytes: u64, protection: u32, cache: u32) -> i32;
    fn nv_rs_file_map_remove(owner: u64) -> *mut c_void;
}

// The fault lock serializes list and cookie state. The outer revoke lock
// prevents file release and parallel zaps while the fault lock is dropped.
static mut FILES: b::list_head = b::list_head {
    next: &raw mut FILES,
    prev: &raw mut FILES,
};
static mut LAST_COOKIE: usize = 0;

pub(super) struct UserdLock;

impl UserdLock {
    pub(super) fn lock() -> Self {
        unsafe { b::mutex_lock(&raw mut nv_rs_rmapi_userd_lock) };
        Self
    }

    fn contexts(&self) -> Contexts {
        Contexts {
            next: unsafe { (*(&raw const FILES)).next },
        }
    }
}

impl Drop for UserdLock {
    fn drop(&mut self) {
        unsafe { b::mutex_unlock(&raw mut nv_rs_rmapi_userd_lock) };
    }
}

pub(super) struct RevokeLock;

impl RevokeLock {
    pub(super) fn lock() -> Self {
        unsafe { b::mutex_lock(&raw mut nv_rs_rmapi_userd_revoke_lock) };
        Self
    }
}

impl Drop for RevokeLock {
    fn drop(&mut self) {
        unsafe { b::mutex_unlock(&raw mut nv_rs_rmapi_userd_revoke_lock) };
    }
}

struct Contexts {
    next: *mut b::list_head,
}

impl Contexts {
    // A fault-lock guard protects the list while obtaining each next pointer.
    fn next(&mut self, _guard: &UserdLock) -> Option<*mut FileContext> {
        if self.next == &raw mut FILES {
            return None;
        }
        unsafe {
            let context = self.next.cast::<u8>().sub(USERD_LINK_OFFSET).cast::<FileContext>();
            self.next = (*self.next).next;
            Some(context)
        }
    }
}

pub(super) unsafe fn unlink(_guard: &UserdLock, context: *mut FileContext) {
    unsafe {
        let link = &raw mut (*context).userd_link;
        (*(*link).next).prev = (*link).prev;
        (*(*link).prev).next = (*link).next;
        b::INIT_LIST_HEAD(link);
    }
}

fn block_available(guard: &UserdLock, gpu_id: u32, block: u32, owner: u64) -> bool {
    let mut contexts = guard.contexts();
    while let Some(context) = contexts.next(guard) {
        unsafe {
            if (*context).userd_gpu_id == gpu_id
                && (*context).userd_block == block
                && ((*context).userd_map_refs == 0
                    || (*(*context).userd_control).private_data.addr() as u64 != owner)
            {
                return false;
            }
        }
    }
    true
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_userd_block_available(gpu_id: u32, block: u32, owner: u64) -> bool {
    block_available(&UserdLock::lock(), gpu_id, block, owner)
}

unsafe fn admitted(context: *mut FileContext, gpu_id: u32) -> bool {
    unsafe {
        let minor = (*context).gpu as usize;
        if minor >= MAX_GPUS {
            return false;
        }
        let _device = DeviceLock::lock();
        let node = gpu_node(minor);
        (*node).live
            && (*node).generation == (*context).generation
            && (*node).gpu_id == gpu_id
            && (*node).userd_runtime_live
    }
}

// The caller holds the fault lock, including the C fallback mmap path.
#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_rmapi_userd_live_locked(context: *mut c_void) -> bool {
    let context = context.cast::<FileContext>();
    unsafe { (*context).userd_map_refs != 0 && admitted(context, (*context).userd_gpu_id) }
}

struct UserdPage {
    physical: u64,
    address: u64,
}

unsafe fn validate_page(
    source: *mut FileContext,
    target: *mut b::file,
    gpu_id: u32,
    offset: u64,
) -> Option<(*mut FileContext, UserdPage)> {
    unsafe {
        if target.is_null() || (*target).f_op != &raw const nv_rs_rmapi_gpu_operations {
            return None;
        }
        let context = (*target).private_data.cast::<FileContext>();
        if context.is_null() || (*context).owner != context.addr() as u64 {
            return None;
        }
        let control = (*context).control;
        let minor = (*context).gpu as usize;
        if (!control.is_null() && control != (*source).file) || minor >= MAX_GPUS {
            return None;
        }
        // The RMAPI mutex is held by the caller, so the slot cannot be replaced.
        let node = gpu_node(minor);
        if !(*node).live || (*node).gpu_id != gpu_id {
            return None;
        }
        let mut page = UserdPage { physical: 0, address: 0 };
        if !nv_rs_gpu_slot_validate_bar1(
            minor as u32,
            (*context).generation,
            offset & !PAGE_MASK,
            PAGE_SIZE as u64,
            offset,
            &mut page.physical,
            &mut page.address,
        ) || page.physical & PAGE_MASK != 0 {
            return None;
        }
        Some((context, page))
    }
}

unsafe fn reserve_page(
    guard: &UserdLock,
    context: *mut FileContext,
    source: *mut FileContext,
    gpu_id: u32,
    block: u32,
    page: UserdPage,
) -> Option<(u64, usize)> {
    unsafe {
        if !admitted(context, gpu_id) {
            return None;
        }
        let active_cookie = (*context).userd_pgoff;
        if active_cookie != 0 {
            if (*context).userd_map_refs == 0
                || (*context).userd_control != (*source).file
                || (*context).userd_gpu_id != gpu_id
                || (*context).userd_block != block
            {
                return None;
            }
            (*context).userd_map_refs = (*context).userd_map_refs.checked_add(1)?;
            return Some((page.address, active_cookie));
        }
        let last = ptr::read(&raw const LAST_COOKIE);
        if last >= COOKIE_LIMIT || !block_available(guard, gpu_id, block, (*source).owner) {
            return None;
        }
        b::mutex_lock(&raw mut nv_rs_rmapi_alloc_lock);
        let status = nv_rs_file_map_insert_io((*context).owner, page.physical, PAGE_SIZE as u64, 3, 2);
        if status != 0 {
            b::mutex_unlock(&raw mut nv_rs_rmapi_alloc_lock);
            return None;
        }
        let cookie = last.wrapping_add(1);
        // The GPU file survives its VMAs, and retains the verified owner file.
        (*context).userd_control = b::get_file((*source).file);
        (*context).userd_gpu_id = gpu_id;
        (*context).userd_block = block;
        (*context).userd_map_refs = 1;
        (*context).userd_file = true;
        (*context).userd_pgoff = cookie;
        ptr::write(&raw mut LAST_COOKIE, cookie);
        b::list_add_tail(&raw mut (*context).userd_link, &raw mut FILES);
        b::mutex_unlock(&raw mut nv_rs_rmapi_alloc_lock);
        Some((page.address, cookie))
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_map_pascal_userd(
    gpu_id: u32,
    offset: u64,
    length: u64,
    descriptor: i32,
    owner: u64,
    block: u32,
    address: *mut u64,
    cookie: *mut u64,
) -> u32 {
    let source = ptr::with_exposed_provenance_mut::<FileContext>(owner as usize);
    if source.is_null()
        || PAGE_SIZE != 4096
        || address.is_null()
        || cookie.is_null()
        || length == 0
        || length > USERD_CHANNEL_BYTES - (offset & (USERD_CHANNEL_BYTES - 1))
        || offset & !PAGE_MASK != USERD_START + (u64::from(block) << b::PAGE_SHIFT)
        || unsafe { (*source).gpu != -1 }
    {
        return INVALID_ARGUMENT;
    }
    unsafe {
        let target = FileRef(b::fget(descriptor as u32));
        let Some((context, page)) = validate_page(source, target.0, gpu_id, offset) else {
            return INVALID_ARGUMENT;
        };
        let guard = UserdLock::lock();
        let Some((mapped_address, mapped_cookie)) =
            reserve_page(&guard, context, source, gpu_id, block, page)
        else {
            return INVALID_ARGUMENT;
        };
        address.write(mapped_address);
        cookie.write(mapped_cookie as u64);
        0
    }
}

unsafe fn revoke(
    _revoke: &RevokeLock,
    guard: UserdLock,
    context: *mut FileContext,
) -> UserdLock {
    unsafe {
        let control = (*context).userd_control;
        let start = ((*context).userd_pgoff as i64) << b::PAGE_SHIFT;
        (*context).userd_map_refs = 0;
        drop(guard);
        b::unmap_mapping_range((*(*context).file).f_mapping, start, PAGE_SIZE as i64, 1);
        let guard = UserdLock::lock();
        b::mutex_lock(&raw mut nv_rs_rmapi_alloc_lock);
        nv_rs_file_map_remove((*context).owner);
        b::mutex_unlock(&raw mut nv_rs_rmapi_alloc_lock);
        unlink(&guard, context);
        (*context).userd_pgoff = 0;
        (*context).userd_control = ptr::null_mut();
        b::fput(control);
        guard
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_unmap_pascal_userd(cookie: u64) {
    let revoker = RevokeLock::lock();
    let guard = UserdLock::lock();
    let mut contexts = guard.contexts();
    while let Some(context) = contexts.next(&guard) {
        unsafe {
            if (*context).userd_pgoff as u64 == cookie {
                let Some(remaining) = (*context).userd_map_refs.checked_sub(1) else {
                    return;
                };
                (*context).userd_map_refs = remaining;
                if remaining == 0 {
                    drop(revoke(&revoker, guard, context));
                }
                return;
            }
        }
    }
}

fn revoke_where(
    revoker: &RevokeLock,
    mut guard: UserdLock,
    mut matches: impl FnMut(*mut FileContext) -> bool,
) {
    let mut contexts = guard.contexts();
    while let Some(context) = contexts.next(&guard) {
        if matches(context) {
            guard = unsafe { revoke(revoker, guard, context) };
        }
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_revoke_gpu_userd(minor: i32, generation: u32) {
    let revoker = RevokeLock::lock();
    revoke_where(&revoker, UserdLock::lock(), |context| unsafe {
        (*context).gpu == minor && (*context).generation == generation
    });
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_revoke_runtime_userd(gpu_id: u32, pm_lost: bool) {
    let revoker = RevokeLock::lock();
    let guard = UserdLock::lock();
    {
        let device = DeviceLock::lock();
        if let Some(node) = device.node(gpu_id) {
            unsafe {
                (*node).userd_runtime_live = false;
                (*node).userd_pm_lost |= pm_lost;
            }
        }
    }
    revoke_where(&revoker, guard, |context| unsafe { (*context).userd_gpu_id == gpu_id });
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_runtime_userd_ready(gpu_id: u32, verified_pm_resume: bool) {
    let _revoker = RevokeLock::lock();
    let _guard = UserdLock::lock();
    let device = DeviceLock::lock();
    if let Some(node) = device.node(gpu_id) {
        unsafe {
            if !(*node).pascal_userd_gpu {
                return;
            }
            if verified_pm_resume {
                (*node).userd_pm_lost = false;
            } else if !(*node).userd_pm_lost {
                #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
                if (*node).bar1.pm_blocked { return; }
                (*node).userd_runtime_live = true;
            }
        }
    }
}
