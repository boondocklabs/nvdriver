// SPDX-License-Identifier: MIT

//! Guest checks for physical ROM backing, cache modes and device DMA visibility.

use core::mem::MaybeUninit;
use kernel::alloc::KVVec;

use super::{
    fixture::{nv_rs_rom_fw_vm_audit, nv_rs_rom_fw_vm_fail_wb, nv_rs_rom_fw_vm_last_free, Audit},
    *,
};

unsafe extern "C" {
    fn vm_edu_check_firmware_dma(
        pci: *mut c_void,
        source: u64,
        expected: *const u8,
        bytes: u64,
        checks: *mut u32,
    );
}

#[repr(C)]
struct Pending {
    context: *mut c_void,
    token: u64,
}

#[repr(C)]
struct TestResult {
    checks: u32,
    uc_pages: u32,
    cached_pages: u32,
    wb_pages: u32,
    wb_retries: u32,
    removed: u32,
    dma_bytes: u64,
}

const _: () =
    assert!(core::mem::size_of::<Pending>() == 16 && core::mem::size_of::<TestResult>() == 32);

macro_rules! check {
    ($result:ident, $condition:expr) => {
        assert!($condition);
        $result.checks += 1;
    };
}

fn pattern(offset: usize) -> u8 {
    (offset * 13 + 97) as u8
}

fn checksum(data: &[u8]) -> u64 {
    data.iter().fold(14695981039346656037, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
    })
}

fn check_pages(audit: &Audit, uncached: bool, result: &mut TestResult) {
    const PRESENT: u64 = 1 << bindings::_PAGE_BIT_PRESENT;
    const PAT: u64 = 1 << bindings::_PAGE_BIT_PAT;
    const PAT_LARGE: u64 = 1 << bindings::_PAGE_BIT_PAT_LARGE;
    const PAT_SHIFT: u32 = bindings::_PAGE_BIT_PAT_LARGE - bindings::_PAGE_BIT_PAT;
    const CACHE_MASK: u64 = PAT | (1 << bindings::_PAGE_BIT_PWT) | (1 << bindings::_PAGE_BIT_PCD);
    let mode = if uncached {
        bindings::page_cache_mode__PAGE_CACHE_MODE_UC_MINUS
    } else {
        bindings::page_cache_mode__PAGE_CACHE_MODE_WB
    };
    let expected = unsafe { bindings::cachemode2protval(mode) } as u64 & CACHE_MASK;
    let pages = audit.pages as usize;
    check!(result, pages > 0 && pages <= audit.pfn.len());
    check!(result, audit.allocated == (pages * PAGE_SIZE) as u64);
    for index in 0..pages {
        let flags = audit.pte[index];
        check!(result, audit.pfn[index] == audit.pfn[0] + index as u64);
        check!(result, flags & PRESENT != 0);
        let cache_flags = if audit.level[index] > bindings::pg_level_PG_LEVEL_4K {
            (flags & !(PAT | PAT_LARGE)) | ((flags & PAT_LARGE) >> PAT_SHIFT)
        } else {
            flags
        };
        check!(result, cache_flags & CACHE_MASK == expected);
    }
}

fn spec(bytes: u64, uncached: bool) -> Spec {
    Spec {
        bytes,
        alignment: 0,
        address_space: 1,
        cpu_cache: u32::from(uncached),
        physically_contiguous: 1,
        reserved: 0,
        flags: 0,
    }
}

#[no_mangle]
unsafe extern "C" fn vm_rom_fw_test(pci: *mut c_void, result: *mut TestResult) -> i32 {
    const PAGE: u64 = PAGE_SIZE as u64;
    let cases = [
        (3 * PAGE + 17, PAGE, true, true),
        (PAGE + 7, PAGE, false, false),
        (0x80000, 0x10000, true, false),
    ];
    unsafe { result.write_bytes(0, 1) };
    let result = unsafe { &mut *result };
    let mut audit = KBox::<Audit>::new_uninit(GFP_KERNEL).unwrap();
    let mut data = KVVec::with_capacity(MAX_BYTES, GFP_KERNEL).unwrap();
    result.checks += 1;
    for offset in 0..MAX_BYTES {
        data.push(pattern(offset), GFP_KERNEL).unwrap();
    }

    for (bytes, alignment, uncached, exercise_retry) in cases {
        let mut context = ptr::null_mut();
        let (mut token, mut cookie) = (0, 0);
        let mut info = MaybeUninit::<Info>::uninit();
        let spec = spec(bytes, uncached);
        unsafe {
            check!(
                result,
                nv_rs_rom_fw_create(pci, 32, alignment, &mut context) == 0
            );
            check!(
                result,
                nv_rs_rom_fw_desc_create(context, &spec, &mut token) == 0 && token != 0
            );
            check!(result, nv_rs_rom_fw_tag(context, token, 0x3d) == 0);
            check!(result, nv_rs_rom_fw_allocate(context, token) == 0);
            check!(
                result,
                nv_rs_rom_fw_info(context, token, info.as_mut_ptr()) == EINVAL
            );
            check!(
                result,
                nv_rs_rom_fw_map(context, token, 0, bytes, 1, 3, &mut cookie) == 0 && cookie != 0
            );
            check!(
                result,
                nv_rs_rom_fw_copy(context, token, cookie, data.as_ptr(), bytes) == 0
            );
            check!(
                result,
                nv_rs_rom_fw_vm_audit(context, token, audit.as_mut_ptr()) == 0
            );
            let page_audit = audit.assume_init_ref();
            check_pages(page_audit, uncached, result);
            check!(result, page_audit.hash == checksum(&data[..bytes as usize]));
            if uncached {
                result.uc_pages += page_audit.pages;
            } else {
                result.cached_pages += page_audit.pages;
            }

            check!(result, nv_rs_rom_fw_unmap(context, token, cookie) == 0);
            check!(
                result,
                nv_rs_rom_fw_info(context, token, info.as_mut_ptr()) == 0
            );
            let info_view = info.assume_init_ref();
            check!(
                result,
                info_view.bytes == bytes
                    && info_view.cpu_cache == spec.cpu_cache
                    && info_view.physically_contiguous != 0
                    && info_view.tag == 0x3d
                    && info_view.copied != 0
            );
            check!(
                result,
                info_view.dma_address + info_view.allocated_bytes - 1 <= u64::from(u32::MAX)
                    && info_view.dma_address & (alignment - 1) == 0
            );
            if exercise_retry {
                vm_edu_check_firmware_dma(
                    pci,
                    info_view.dma_address,
                    data.as_ptr(),
                    bytes,
                    &mut result.checks,
                );
                result.dma_bytes += bytes;
                nv_rs_rom_fw_vm_fail_wb(1);
                check!(result, nv_rs_rom_fw_free(context, token) == EIO);
                check!(
                    result,
                    nv_rs_rom_fw_info(context, token, info.as_mut_ptr()) == EINVAL
                );
                check!(result, nv_rs_rom_fw_close(context) == EBUSY);
                check!(result, nv_rs_rom_fw_destroy(context, token) == EBUSY);
                check!(
                    result,
                    nv_rs_rom_fw_vm_audit(context, token, audit.as_mut_ptr()) == 0
                );
                check_pages(audit.assume_init_ref(), true, result);
                result.wb_retries += 1;
            }

            check!(result, nv_rs_rom_fw_free(context, token) == 0);
            nv_rs_rom_fw_vm_last_free(audit.as_mut_ptr());
            let page_audit = audit.assume_init_ref();
            check_pages(page_audit, false, result);
            result.wb_pages += page_audit.pages;
            check!(result, nv_rs_rom_fw_destroy(context, token) == 0);
            check!(result, nv_rs_rom_fw_close(context) == 0);
        }
    }
    0
}

#[no_mangle]
unsafe extern "C" fn vm_rom_fw_hold(
    pci: *mut c_void,
    pending: *mut Pending,
    result: *mut TestResult,
) -> i32 {
    let result = unsafe { &mut *result };
    let mut context = ptr::null_mut();
    let (mut token, mut cookie) = (0, 0);
    let data = core::array::from_fn::<_, 17, _>(pattern);
    let spec = spec(data.len() as u64, true);
    let mut info = MaybeUninit::<Info>::uninit();
    let mut audit = KBox::<Audit>::new_uninit(GFP_KERNEL).unwrap();
    result.checks += 1;
    unsafe {
        check!(
            result,
            nv_rs_rom_fw_create(pci, 32, PAGE_SIZE as u64, &mut context) == 0
        );
        check!(
            result,
            nv_rs_rom_fw_desc_create(context, &spec, &mut token) == 0
        );
        check!(result, nv_rs_rom_fw_tag(context, token, 0x3d) == 0);
        check!(result, nv_rs_rom_fw_allocate(context, token) == 0);
        check!(
            result,
            nv_rs_rom_fw_map(context, token, 0, spec.bytes, 1, 3, &mut cookie) == 0
        );
        check!(
            result,
            nv_rs_rom_fw_copy(context, token, cookie, data.as_ptr(), spec.bytes) == 0
        );
        check!(
            result,
            nv_rs_rom_fw_vm_audit(context, token, audit.as_mut_ptr()) == 0
        );
        let page_audit = audit.assume_init_ref();
        check_pages(page_audit, true, result);
        result.uc_pages += page_audit.pages;
        check!(result, nv_rs_rom_fw_unmap(context, token, cookie) == 0);
        check!(
            result,
            nv_rs_rom_fw_info(context, token, info.as_mut_ptr()) == 0
        );
        pending.write(Pending { context, token });
    }
    0
}

#[no_mangle]
unsafe extern "C" fn vm_rom_fw_removed(pending: *mut Pending, result: *mut TestResult) -> i32 {
    let result = unsafe { &mut *result };
    let Pending { context, token } = unsafe { pending.read() };
    let mut info = MaybeUninit::<Info>::uninit();
    let mut cookie = 0;
    let mut audit = KBox::<Audit>::new_uninit(GFP_KERNEL).unwrap();
    result.checks += 1;
    unsafe {
        check!(
            result,
            nv_rs_rom_fw_info(context, token, info.as_mut_ptr()) == ENODEV
        );
        check!(
            result,
            nv_rs_rom_fw_map(context, token, 0, 17, 1, 3, &mut cookie) == ENODEV
        );
        check!(result, nv_rs_rom_fw_free(context, token) == 0);
        nv_rs_rom_fw_vm_last_free(audit.as_mut_ptr());
        let page_audit = audit.assume_init_ref();
        check_pages(page_audit, false, result);
        result.wb_pages += page_audit.pages;
        check!(result, nv_rs_rom_fw_destroy(context, token) == 0);
        check!(result, nv_rs_rom_fw_close(context) == 0);
    }
    result.removed += 1;
    0
}
