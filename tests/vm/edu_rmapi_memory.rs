// SPDX-License-Identifier: MIT

//! Guest RMAPI backing checks using Linux cache and IOMMU state.

use core::{ffi::c_void, ptr};
use kernel::{
    bindings as b,
    prelude::*,
    uaccess::{UserPtr, UserSlice},
};

const __LOG_PREFIX: &[u8] = b"nv_rs_edu_test\0";
const PAGES: usize = 16;
const PAGE_SIZE: usize = b::PAGE_SIZE;
const BYTES: usize = PAGES * PAGE_SIZE;
const CACHE_PAT: usize = 1 << b::_PAGE_BIT_PAT;
const CACHE_PAT_LARGE: usize = 1 << b::_PAGE_BIT_PAT_LARGE;
const PAT_SHIFT: u32 = b::_PAGE_BIT_PAT_LARGE - b::_PAGE_BIT_PAT;
const CACHE_MASK: usize = CACHE_PAT | (1 << b::_PAGE_BIT_PWT) | (1 << b::_PAGE_BIT_PCD);
const EIO: i32 = -(b::EIO as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const EPROTO: i32 = -(b::EPROTO as i32);
const ERANGE: i32 = -(b::ERANGE as i32);

unsafe extern "C" {
    fn nv_rs_rmapi_os_alloc_pages(
        count: u64,
        page: u64,
        contiguous: bool,
        cache: u32,
        token: *mut u64,
    ) -> u32;
    fn nv_rs_rmapi_os_free_pages(token: u64);
    fn nv_rs_rmapi_os_page_phys(token: u64, index: u64, phys: *mut u64) -> u32;
    fn nv_rs_rmapi_os_page_dma(gpu_id: u32, token: u64, index: u64, dma: *mut u64) -> u32;
    fn nv_rs_rmapi_os_kernel_write(token: u64, offset: u64, data: *const u8, len: usize) -> u32;
    fn nv_rs_rmapi_os_lock_user_pages(
        address: u64,
        count: u64,
        writable: bool,
        token: *mut u64,
    ) -> u32;
    fn nv_rs_rmapi_os_unlock_user_pages(token: u64);
}

// Inspect Linux's actual page tables, independent of the RMAPI mapping code.
#[no_mangle]
unsafe extern "C" fn vm_rmapi_pte_cache_is(address: usize, mode: b::page_cache_mode) -> bool {
    let mut level = 0;
    let entry = unsafe { b::lookup_address(address, &mut level) };
    if entry.is_null() {
        return false;
    }
    let value = unsafe { ptr::read_volatile(&raw const (*entry).pte) } as usize;
    let value = if level > b::pg_level_PG_LEVEL_4K {
        (value & !(CACHE_PAT | CACHE_PAT_LARGE)) | ((value & CACHE_PAT_LARGE) >> PAT_SHIFT)
    } else {
        value
    };
    value & CACHE_MASK == unsafe { b::cachemode2protval(mode) } & CACHE_MASK
}

#[no_mangle]
unsafe extern "C" fn vm_rmapi_page_cache_is(phys: u64, uncached: bool) -> bool {
    let mode = if uncached {
        b::page_cache_mode__PAGE_CACHE_MODE_UC_MINUS
    } else {
        b::page_cache_mode__PAGE_CACHE_MODE_WB
    };
    let linear_map = unsafe { ptr::read_volatile(&raw const b::page_offset_base) };
    let address = linear_map + (phys as usize & !(PAGE_SIZE - 1));
    unsafe { vm_rmapi_pte_cache_is(address, mode) }
}

#[no_mangle]
unsafe extern "C" fn vm_rmapi_sysmem_check(device: *mut b::device, gpu_id: u32, cache: u32) -> i32 {
    let mut token = 0;
    let mut first = 0;
    let mut phys = [0; PAGES];
    let mut status = unsafe {
        let domain = b::iommu_get_domain_for_dev(device);
        let translated = !domain.is_null()
            && matches!(
                (*domain).type_,
                b::IOMMU_DOMAIN_DMA | b::IOMMU_DOMAIN_DMA_FQ
            );
        (|| {
            if nv_rs_rmapi_os_alloc_pages(PAGES as u64, PAGE_SIZE as u64, false, cache, &mut token)
                != 0
            {
                return Err(ENOMEM);
            }
            // Force the kernel vmap before reading the DMA and PTE state.
            if nv_rs_rmapi_os_kernel_write(token, (15 * PAGE_SIZE + 7) as u64, &0x5a, 1) != 0 {
                return Err(EIO);
            }
            for (index, phys) in phys.iter_mut().enumerate() {
                let mut dma = 0;
                if nv_rs_rmapi_os_page_dma(gpu_id, token, index as u64, &mut dma) != 0
                    || nv_rs_rmapi_os_page_phys(token, index as u64, phys) != 0
                {
                    return Err(EIO);
                }
                if index == 0 {
                    first = dma;
                }
                let expected = if translated {
                    first + (index * PAGE_SIZE) as u64
                } else {
                    *phys
                };
                if dma != expected {
                    return Err(ERANGE);
                }
                if !vm_rmapi_page_cache_is(*phys, cache != 0) {
                    return Err(EPROTO);
                }
            }
            Ok(())
        })()
    };

    if token != 0 {
        unsafe { nv_rs_rmapi_os_free_pages(token) };
    }
    // After release, inspect only page table entries, never the freed memory.
    if status.is_ok()
        && phys
            .iter()
            .any(|&phys| !unsafe { vm_rmapi_page_cache_is(phys, false) })
    {
        status = Err(EPROTO);
    }
    status_with_log(status, "system memory", cache)
}

fn status_with_log(status: core::result::Result<(), i32>, test: &str, cache: u32) -> i32 {
    match status {
        Ok(()) => 0,
        Err(error) => {
            pr_err!(
                "NV_RS_VM_FAIL rmapi {} (cache type {}): {}\n",
                test,
                cache,
                error
            );
            error
        }
    }
}

#[no_mangle]
unsafe extern "C" fn vm_rmapi_anonymous_pin_check() -> i32 {
    // Linux mmap flags for a writable anonymous mapping in the insmod task.
    const READ_WRITE: usize = 3;
    const PRIVATE_ANONYMOUS: usize = 0x02 | 0x20;
    let user = unsafe { b::vm_mmap(ptr::null_mut(), 0, BYTES, READ_WRITE, PRIVATE_ANONYMOUS, 0) };
    if (user as isize) < 0 {
        return status_with_log(Err(user as i32), "pinned user pages mmap", 0);
    }

    let mut token = 0;
    let mut status = unsafe {
        (|| {
            if nv_rs_rmapi_os_lock_user_pages(user as u64, PAGES as u64, true, &mut token) != 0 {
                return Err(ENOMEM);
            }
            let offset = 9 * PAGE_SIZE + 1;
            if nv_rs_rmapi_os_kernel_write(token, offset as u64, &0x3c, 1) != 0 {
                return Err(EIO);
            }
            let mut reader = UserSlice::new(UserPtr::from_addr(user + offset), 1).reader();
            if reader.read::<u8>() != Ok(0x3c) {
                return Err(EPROTO);
            }
            Ok(())
        })()
    };

    if token != 0 {
        unsafe { nv_rs_rmapi_os_unlock_user_pages(token) };
    }
    token = 0;
    unsafe { b::vm_munmap(user, BYTES) };

    if status.is_ok()
        && unsafe { nv_rs_rmapi_os_lock_user_pages(user as u64, PAGES as u64, true, &mut token) }
            != 0x1e
    {
        status = Err(-(b::EFAULT as i32));
    }
    if token != 0 {
        unsafe { nv_rs_rmapi_os_unlock_user_pages(token) };
    }
    status_with_log(status, "pinned user pages", 0)
}
