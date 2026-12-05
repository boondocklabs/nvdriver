// SPDX-License-Identifier: MIT

//! Exercise the system-memory ABI through bindings generated from its C header.

use core::{
    ffi::c_void,
    mem::MaybeUninit,
    ptr::{self, NonNull},
};
use std::alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout};

#[allow(dead_code, non_camel_case_types)]
mod abi {
    include!(env!("NV_RS_SYSMEM_HEADER_BINDINGS"));
}
use abi::*;

const _: () = assert!(size_of::<nv_rs_sysmem_config>() == 64);
const _: () = assert!(size_of::<nv_rs_sysmem_info>() == 48);

unsafe extern "C" {
    fn fixture_dma_alloc_calls() -> u32;
}

struct Storage {
    pointer: NonNull<u8>,
    layout: Layout,
}

impl Storage {
    fn new(bytes: usize, alignment: usize) -> Self {
        let layout = Layout::from_size_align(bytes, alignment).unwrap();
        assert!(layout.size() > 0);
        let pointer = NonNull::new(unsafe { alloc_zeroed(layout) })
            .unwrap_or_else(|| handle_alloc_error(layout));
        Self { pointer, layout }
    }

    fn as_ptr(&self) -> *mut c_void {
        self.pointer.as_ptr().cast()
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        unsafe { dealloc(self.pointer.as_ptr(), self.layout) };
    }
}

fn put32(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
}

fn put64(buffer: &mut [u8], offset: usize, value: u64) {
    buffer[offset..offset + 8].copy_from_slice(&value.to_ne_bytes());
}

fn get32(buffer: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes(buffer[offset..offset + 4].try_into().unwrap())
}

macro_rules! check {
    ($checks:ident, $condition:expr) => {
        assert!($condition);
        $checks += 1;
    };
}

/// The caller retains the fixture PCI and GPU handles through the final close.
pub(super) unsafe fn exercise(pci: *mut c_void, gpu: *mut c_void, ready: bool) -> u32 {
    let mut checks = 0;
    let before = unsafe { fixture_dma_alloc_calls() };
    let mut initialized = 99;
    let mut request = [0_u8; 48];
    let mut params = [0_u8; 128];
    let mut info = MaybeUninit::uninit();
    let mut config = nv_rs_sysmem_config {
        root: 1,
        parent: 2,
        object: 3,
        dma_bits: 32,
        max_segment: 65536,
        boundary_mask: 65535,
        os_page: 4096,
        gpu_page: 4096,
        privilege: 0,
        cache_mode: 1,
        flags: 0,
        reserved: 0,
    };

    unsafe {
        let owner_storage = Storage::new(nv_rs_sysmem_state_size(), nv_rs_sysmem_state_align());
        let pin_storage = Storage::new(nv_rs_sysmem_pin_size(), nv_rs_sysmem_pin_align());
        let pin2_storage = Storage::new(nv_rs_sysmem_pin_size(), nv_rs_sysmem_pin_align());
        let owner = owner_storage.as_ptr();
        let pin = pin_storage.as_ptr();
        let pin2 = pin2_storage.as_ptr();

        check!(
            checks,
            owner.addr().is_multiple_of(nv_rs_sysmem_state_align())
        );
        check!(checks, pin.addr().is_multiple_of(nv_rs_sysmem_pin_align()));
        check!(
            checks,
            nv_rs_sysmem_prepare(
                pci.cast(),
                ptr::null_mut(),
                &config,
                owner,
                &mut initialized
            ) == -22
                && initialized == 0
        );
        config.max_segment = 0;
        check!(
            checks,
            nv_rs_sysmem_prepare(pci.cast(), gpu, &config, owner, &mut initialized) == -22
                && initialized == 1
        );
        check!(checks, nv_rs_sysmem_close(owner) == 0);
        config.max_segment = 65536;
        check!(
            checks,
            nv_rs_sysmem_prepare(pci.cast(), gpu, &config, owner, &mut initialized) == 0
                && initialized == 1
        );

        for (index, value) in [1, 2, 3, 0x3e].into_iter().enumerate() {
            put32(&mut request, index * 4, value);
        }
        put64(&mut request, 16, 1);
        put32(&mut request, 32, 128);
        request[44..48].fill(0xa5);
        put32(&mut params, 0, 1);
        put32(&mut params, 24, 0x22000000);
        put64(&mut params, 64, 4097);
        let allocate = |owner, request: &mut [u8], params: &mut [u8]| {
            nv_rs_sysmem_allocate(
                owner,
                request.as_mut_ptr().cast(),
                request.len(),
                params.as_mut_ptr().cast(),
                params.len(),
            )
        };
        check!(
            checks,
            allocate(ptr::null_mut(), &mut request, &mut params) == 0x1f
        );
        check!(
            checks,
            allocate(owner, &mut request[..47], &mut params) == 0x1f
        );
        put64(&mut request, 16, 0);
        check!(checks, allocate(owner, &mut request, &mut params) == 0x1f);
        put64(&mut request, 16, 1);
        put32(&mut request, 0, 99);
        check!(
            checks,
            allocate(owner, &mut request, &mut params) == 0x23 && get32(&request, 40) == 0x23
        );
        put32(&mut request, 0, 1);
        let expected = if ready { 0 } else { 0x40 };
        check!(
            checks,
            allocate(owner, &mut request, &mut params) == expected
        );
        check!(
            checks,
            get32(&request, 40) == expected && get32(&request, 44) == 0xa5a5a5a5
        );

        if ready {
            check!(checks, nv_rs_sysmem_info(owner, info.as_mut_ptr()) == 0);
            let info = info.assume_init();
            check!(
                checks,
                (info.root, info.parent, info.object, info.size, info.limit)
                    == (1, 2, 3, 8192, 8191)
            );
            check!(checks, info.device_address != 0 && info.reserved == 0);
            check!(checks, nv_rs_sysmem_sync(owner, 1, 0, 8192) == 0);
            check!(checks, nv_rs_sysmem_sync(owner, 2, 4096, 4096) == 0);
            check!(checks, nv_rs_sysmem_sync(owner, 3, 0, 8192) == 0x1f);
            check!(checks, nv_rs_sysmem_sync(owner, 1, 8192, 1) == 0x1f);
            check!(checks, nv_rs_sysmem_pin(owner, 1, pin) == 0);
            check!(checks, nv_rs_sysmem_pin(owner, 2, pin2) == 0);
            check!(checks, nv_rs_sysmem_close(owner) == 0x63);
            check!(checks, nv_rs_sysmem_unpin(owner, pin) == 0);
            check!(checks, nv_rs_sysmem_unpin(owner, pin) == 0x1f);
            check!(checks, nv_rs_sysmem_unpin(owner, pin2) == 0);
        } else {
            check!(checks, fixture_dma_alloc_calls() == before);
            check!(checks, nv_rs_sysmem_info(owner, info.as_mut_ptr()) == 0x40);
        }

        check!(checks, nv_rs_sysmem_close(owner) == 0);
        check!(checks, nv_rs_sysmem_close(owner) == 0x40);
    }
    checks
}
