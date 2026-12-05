// SPDX-License-Identifier: MIT

//! Registry and GPU register fixtures for the QEMU EDU guest.

use core::{
    ffi::{c_char, c_void},
    ptr,
};
use kernel::bindings;

unsafe extern "C" {
    fn nv_rs_registry_open(out: *mut *mut c_void) -> i32;
    fn nv_rs_registry_close(registry: *mut c_void) -> i32;
    fn nv_rs_registry_read(
        registry: *mut c_void,
        key: *const c_char,
        status: *mut u32,
        value: *mut u32,
    ) -> i32;
    fn nv_rs_registry_read_string(
        registry: *mut c_void,
        key: *const c_char,
        status: *mut u32,
        value: *mut c_void,
        bytes: *mut u32,
    ) -> i32;
    fn nv_rs_registry_write(
        registry: *mut c_void,
        per_gpu: bool,
        key: *const c_char,
        kind: u32,
        data: *const c_void,
        len: usize,
    ) -> i32;
}

#[no_mangle]
unsafe extern "C" fn vm_registry_native_check() -> u32 {
    let mut registry = ptr::null_mut();
    let (mut status, mut value) = (0, 0);
    let value_string = b"a\0b";
    let mut buffer = [1u8, 0, 0];
    let mut bytes = 2;
    unsafe {
        assert!(nv_rs_registry_open(&mut registry) == 0 && !registry.is_null());
        assert!(
            nv_rs_registry_read(registry, c"Probe".as_ptr(), &mut status, &mut value) == 0
                && status == 0
                && value == 0x13
        );
        assert!(
            nv_rs_registry_read(registry, c"DUP".as_ptr(), &mut status, &mut value) == 0
                && status == 0
                && value == 2
        );
        assert!(
            nv_rs_registry_read(registry, c"Bad".as_ptr(), &mut status, &mut value) == 0
                && status == 0xffff
                && value == 2
        );
        assert_eq!(
            nv_rs_registry_write(
                registry,
                true,
                c"Raw".as_ptr(),
                3,
                value_string.as_ptr().cast(),
                value_string.len()
            ),
            0
        );
        assert!(
            nv_rs_registry_read_string(
                registry,
                c"Raw".as_ptr(),
                &mut status,
                buffer.as_mut_ptr().cast(),
                &mut bytes
            ) == 0
                && status == 0x3a
                && bytes == 0
                && buffer[0] == 0
        );
        bytes = buffer.len() as u32;
        assert!(
            nv_rs_registry_read_string(
                registry,
                c"RAW".as_ptr(),
                &mut status,
                buffer.as_mut_ptr().cast(),
                &mut bytes
            ) == 0
                && status == 0
                && bytes as usize == buffer.len()
                && &buffer == value_string
        );
        assert_eq!(nv_rs_registry_close(registry), 0);
    }
    8
}

// The EDU function has no NVIDIA registers. Supply the GV100 transcript for
// first open, copy engines, PTOP/FUSE topology and framebuffer geometry.
#[no_mangle]
unsafe extern "C" fn vm_rmapi_read32(_: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    const COPY_ENGINES: [u32; 9] = [2, 3, 4, 4, 5, 5, 6, 7, 0xf];
    const TPC_FUSES: [u32; 6] = [0, 0, 0, 1, 0, 1];
    let word = match offset {
        0x1373a0 => 0xa,
        0x21c04 => 1,
        0x104040..=0x104060 if offset & 3 == 0 => COPY_ENGINES[((offset - 0x104040) / 4) as usize],
        0x104034 => 0x40000004,
        0x104038 => 0x40000005,
        0x22430 => 6,
        0x22434 => 7,
        0x21c1c => 0,
        0x21c38..=0x21c4c if offset & 3 == 0 => TPC_FUSES[((offset - 0x21c38) / 4) as usize],
        0x9a050c => 0x111,
        0xa10000..=0xa38000 if (offset - 0xa10000) & 0x7fff == 0 => 0,
        0x20400 => 30 << 8,
        // Match the full V100 geometry in fb_geometry_decodes_gv100_v100_and_cmp100_210.
        0x22438 => 8,
        0x2243c | 0x12006c => 16,
        0x21d38 | 0x21c14 | 0x21c00 => 0,
        0x17e480 => 4 << 28,
        0x14058c | 0x17e58c => (4 << 16) | 96,
        0x9a0590 => 7,
        0x10f590 => 0xbadf_0000,
        _ => return -(bindings::ERANGE as i32),
    };
    unsafe { value.write(word) };
    0
}
