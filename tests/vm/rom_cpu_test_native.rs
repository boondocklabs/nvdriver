// SPDX-License-Identifier: MIT

//! Exercise Linux CPU-only ROM storage through the production adapter.

use core::{ffi::c_void, ptr};
use kernel::bindings;

unsafe extern "C" {
    fn nv_rs_rom_buffer_alloc(bytes: usize) -> *mut c_void;
    fn nv_rs_rom_buffer_free(buffer: *mut c_void);
}

fn pattern(offset: usize) -> u8 {
    (offset * 13 + 97) as u8
}

#[no_mangle]
unsafe extern "C" fn vm_rom_cpu_test() -> i32 {
    const BYTES: usize = 0x80001;
    assert!(unsafe { nv_rs_rom_buffer_alloc(0) }.is_null());
    assert!(unsafe { nv_rs_rom_buffer_alloc(u32::MAX as usize + 1) }.is_null());

    let buffer = unsafe { nv_rs_rom_buffer_alloc(BYTES) }.cast::<u8>();
    assert!(!buffer.is_null());
    assert!(unsafe { bindings::memchr_inv(buffer.cast(), 0, BYTES) }.is_null());
    for offset in 0..BYTES {
        unsafe { ptr::write_volatile(buffer.add(offset), pattern(offset)) };
    }
    for offset in 0..BYTES {
        assert_eq!(
            unsafe { ptr::read_volatile(buffer.add(offset)) },
            pattern(offset)
        );
    }
    unsafe { nv_rs_rom_buffer_free(buffer.cast()) };
    5
}
