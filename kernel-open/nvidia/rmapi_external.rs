// SPDX-License-Identifier: MIT

//! Pinned, externally mapped scatterlists exported through RM object FDs.

use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::nv_rs_alloc_reg_can_admit;
use kernel::{bindings as b, static_lock_class};

use super::{
    rmapi_device_state::nv_rs_rmapi_gpu_dma_bits,
    rmapi_pages::allocate_zeroed,
    rmapi_system_view::{AllocLock, Allocation},
};

const PAGE: u64 = 1 << b::PAGE_SHIFT;
const EINVAL: i32 = -(b::EINVAL as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
type Release = Option<unsafe extern "C" fn(*mut c_void)>;

#[repr(C)]
pub(super) struct External {
    work: b::work_struct,
    release: Release,
    private: *mut c_void,
    owner: *mut b::module,
    pub(super) gpu: u32,
    dma: [u64; 0],
}

static QUEUE: AtomicPtr<b::workqueue_struct> = AtomicPtr::new(ptr::null_mut());

#[allow(improper_ctypes)]
unsafe extern "C" {
    fn nv_rs_sysmem_pool_len() -> u64;
    fn nv_rs_rmapi_total_max_pages() -> u64;
    fn nv_rs_rmapi_memory_max_pages() -> u64;
    fn nv_rs_rmapi_node_lock();
    fn nv_rs_rmapi_node_unlock();
    fn nv_rs_rmapi_os_unlock_user_pages(token: u64);
    #[cfg(not(nv_rs_rmapi_edu))]
    fn nv_rs_rmapi_reg_ext_user_pages(
        client: u32,
        device: u32,
        handle: u32,
        gpu: u32,
        token: u64,
        bytes: u64,
    ) -> u32;
}

pub(super) fn init() -> i32 {
    let queue = unsafe {
        b::alloc_workqueue_noprof(c"nv_rs_ext_rel".as_ptr().cast(), b::wq_flags_WQ_UNBOUND, 0)
    };
    if queue.is_null() {
        return ENOMEM;
    }
    QUEUE.store(queue, Ordering::Release);
    0
}

pub(super) fn drain() {
    let queue = QUEUE.swap(ptr::null_mut(), Ordering::AcqRel);
    if !queue.is_null() {
        unsafe { b::destroy_workqueue(queue) };
    }
}

pub(super) unsafe fn address(backing: *mut External, index: u64) -> u64 {
    unsafe {
        (&raw const (*backing).dma)
            .cast::<u64>()
            .add(index as usize)
            .read()
    }
}

unsafe extern "C" fn release_work(work: *mut b::work_struct) {
    let backing = work.cast::<External>();
    unsafe {
        let (release, private, owner) = ((*backing).release, (*backing).private, (*backing).owner);
        b::kvfree(backing.cast());
        if let Some(release) = release {
            release(private);
        }
        if !owner.is_null() {
            b::module_put(owner);
        }
    }
}

pub(super) unsafe fn destroy(backing: *mut External) {
    unsafe {
        if (*backing).release.is_none() && (*backing).owner.is_null() {
            b::kvfree(backing.cast());
        } else {
            // RM may release an object while holding its node lock. The GEM
            // callback and final module put run outside that lock.
            let queue = QUEUE.load(Ordering::Acquire);
            b::queue_work_on(
                b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                queue,
                &raw mut (*backing).work,
            );
        }
    }
}

#[cfg(not(nv_rs_rmapi_edu))]
unsafe fn copy_sg(
    table: *const b::sg_table,
    count: u64,
    limit: u64,
    out: *mut u64,
) -> Result<(), i32> {
    let mut page = 0;
    let mut sg = unsafe { (*table).sgl };
    for _ in 0..unsafe { (*table).nents } {
        let entry = unsafe { sg.as_ref() }.ok_or(EINVAL)?;
        let address = entry.dma_address;
        #[cfg(CONFIG_NEED_SG_DMA_LENGTH)]
        let len = u64::from(entry.dma_length);
        #[cfg(not(CONFIG_NEED_SG_DMA_LENGTH))]
        let len = u64::from(entry.length);
        if (address | len) & (PAGE - 1) != 0
            || (len != 0 && (address > limit || len - 1 > limit - address))
        {
            return Err(EINVAL);
        }
        for offset in (0..len).step_by(PAGE as usize) {
            if page >= count {
                return Err(EINVAL);
            }
            unsafe { out.add(page as usize).write(address.wrapping_add(offset)) };
            page = page.wrapping_add(1);
        }
        sg = unsafe { b::sg_next(sg) };
    }
    if page != count {
        return Err(EINVAL);
    }
    Ok(())
}

#[cfg(not(nv_rs_rmapi_edu))]
#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_register_external_sgt(
    client: u32,
    device: u32,
    handle: u32,
    gpu: u32,
    table: *const b::sg_table,
    size: u64,
    release: Release,
    private: *mut c_void,
    owner: *mut b::module,
) -> i32 {
    if table.is_null() || unsafe { (*table).sgl.is_null() } || size == 0 || size & (PAGE - 1) != 0 {
        return EINVAL;
    }
    let count = size / PAGE;
    let width = nv_rs_rmapi_gpu_dma_bits(gpu);
    if count > u64::from(u32::MAX) || !(1..=64).contains(&width) {
        return EINVAL;
    }
    let pool = unsafe { nv_rs_sysmem_pool_len() };
    {
        let _lock = AllocLock::lock();
        if !unsafe {
            nv_rs_alloc_reg_can_admit(
                count,
                true,
                false,
                pool,
                nv_rs_rmapi_total_max_pages(),
                nv_rs_rmapi_memory_max_pages(),
            )
        } {
            return ENOMEM;
        }
    }
    let Some(bytes) = (count as usize)
        .checked_mul(mem::size_of::<u64>())
        .and_then(|bytes| bytes.checked_add(mem::size_of::<External>()))
    else {
        return ENOMEM;
    };
    let external = allocate_zeroed(bytes, mem::align_of::<External>()).cast::<External>();
    if external.is_null() {
        return ENOMEM;
    }
    unsafe {
        let limit = u64::MAX >> (64 - width);
        if let Err(error) = copy_sg(table, count, limit, (&raw mut (*external).dma).cast()) {
            b::kvfree(external.cast());
            return error;
        }
        let alloc = allocate_zeroed(mem::size_of::<Allocation>(), mem::align_of::<Allocation>())
            .cast::<Allocation>();
        if alloc.is_null() {
            b::kvfree(external.cast());
            return ENOMEM;
        }
        (*external).gpu = gpu;
        (*external).release = release;
        (*external).private = private;
        (*external).owner = owner;
        b::init_work_with_key(
            &raw mut (*external).work,
            Some(release_work),
            false,
            c"nv_rs_ext_release".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        (*alloc).count = count;
        (*alloc).user_pinned = true;
        (*alloc).writable = true;
        (*alloc).external = external;
        let mut token = 0;
        {
            let _lock = AllocLock::lock();
            if !nv_rs_alloc_reg_insert(alloc.cast(), count, count, 0, true, &mut token) {
                b::kvfree(alloc.cast());
                b::kvfree(external.cast());
                return ENOMEM;
            }
            (*alloc).token = token;
        }
        nv_rs_rmapi_node_lock();
        let status = nv_rs_rmapi_reg_ext_user_pages(client, device, handle, gpu, token, size);
        nv_rs_rmapi_node_unlock();
        if status != 0 {
            // Registration failed. KMS still owns the release callback.
            {
                let _lock = AllocLock::lock();
                (*external).release = None;
                (*external).owner = ptr::null_mut();
            }
            nv_rs_rmapi_os_unlock_user_pages(token);
            return if status == 0x51 { ENOMEM } else { EINVAL };
        }
    }
    0
}

#[cfg(not(nv_rs_rmapi_edu))]
core::arch::global_asm!(
    ".pushsection .export_symbol,\"a\"",
    ".balign 8",
    "__export_symbol_nv_rs_rmapi_register_external_sgt:",
    ".asciz \"\"",
    ".ascii \"\0\"",
    ".balign 8",
    ".quad nv_rs_rmapi_register_external_sgt",
    ".popsection",
);

// Internal allocation registry calls use the Rust definition in this crate.
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_insert};

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_can_admit(
            count: u64,
            pinned: bool,
            pool_reuse: bool,
            pool: u64,
            total: u64,
            scoped: u64,
        ) -> bool;
    fn nv_rs_alloc_reg_insert(alloc: *mut Allocation, count: u64, charge: u64, map_charge: u64, pinned: bool, token: *mut u64) -> bool;
}
