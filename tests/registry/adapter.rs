// SPDX-License-Identifier: MIT

//! Direct registry ABI checks using the Linux driver's registry implementation.

#[path = "../../kernel-open/nvidia/registry_native.rs"]
mod registry;

use core::{
    ffi::{c_void, CStr},
    ptr,
};
use registry::{
    host, nv_rs_registry_close as close, nv_rs_registry_open as open, nv_rs_registry_read as read,
    nv_rs_registry_read_string as read_string, nv_rs_registry_write as write,
};

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    true
}

fn dword(context: *mut c_void, key: &CStr, initial: u32) -> (u32, u32) {
    let (mut status, mut value) = (0xdead, initial);
    assert_eq!(
        unsafe { read(context, key.as_ptr(), &mut status, &mut value) },
        0
    );
    (status, value)
}

fn put(context: *mut c_void, local: bool, key: &CStr, kind: u32, data: &[u8]) {
    let ptr = if data.is_empty() {
        ptr::null()
    } else {
        data.as_ptr().cast()
    };
    assert_eq!(
        unsafe { write(context, local, key.as_ptr(), kind, ptr, data.len()) },
        0
    );
}

fn string(context: *mut c_void, key: Option<&CStr>, capacity: u32) -> (u32, u32, [u8; 32]) {
    let mut status = 0xdead;
    let mut buffer = [0xa5_u8; 32];
    let mut size = capacity;
    let key = key.map_or(ptr::null(), CStr::as_ptr);
    assert_eq!(
        unsafe {
            read_string(
                context,
                key,
                &mut status,
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        },
        0
    );
    (status, size, buffer)
}

fn main() {
    host::fail_at(0);
    host::set_options(Some(c" RMFermiBigPageSize = 0x20000 ; broken; =9; x=; x=1=2; NumericTail=13junk; Overflow=0x100000001;Duplicate=1;duplicate=2;Negative=-1;Plus=+1;Huge=0x10000000000000001;Octal=010;BadOctal=09"));
    let mut context = ptr::null_mut();
    assert_eq!(unsafe { open(&mut context) }, 0);
    assert!(!context.is_null());
    for (key, expected) in [
        (c"rmfermibigpagesize", 0x20000),
        (c"NumericTail", 13),
        (c"Overflow", 1),
        (c"Duplicate", 2),
        (c"Negative", 0),
        (c"Plus", 0),
        (c"Huge", 1),
        (c"Octal", 8),
        (c"BadOctal", 0),
    ] {
        assert_eq!(dword(context, key, 0x12345678), (0, expected));
    }
    assert_eq!(dword(context, c"missing", 0x12345678), (0xffff, 0x12345678));

    let binary = [1, 2, 3, 4, 5];
    put(context, false, c"key", 1, &42_u32.to_ne_bytes());
    put(context, true, c"key", 2, &binary);
    assert_eq!(dword(context, c"KEY", 0), (0, 42));
    put(context, true, c"key", 1, &99_u32.to_ne_bytes());
    assert_eq!(dword(context, c"key", 0), (0, 99));
    put(context, true, c"binary", 2, &binary[..3]);
    assert_eq!(dword(context, c"binary", 0xdead), (0xffff, 0xdead));
    put(context, true, c"binary", 2, &binary);
    assert_eq!(
        dword(context, c"binary", 0),
        (0, u32::from_ne_bytes([1, 2, 3, 4]))
    );

    let (status, size, buffer) = string(context, Some(c"missing"), 32);
    assert_eq!((status, size, &buffer[..2]), (0xffff, 0, &[0, 0xa5][..]));
    put(context, false, c"SuppressClassList", 3, b"c36f 2080\0");
    put(context, true, c"SuppressClassList", 2, &binary);
    let (status, size, buffer) = string(context, Some(c"suppressclasslist"), 32);
    assert_eq!((status, size, &buffer[..10]), (0, 10, &b"c36f 2080\0"[..]));
    put(context, true, c"SuppressClassList", 3, b"90f1\0");
    for (capacity, expected) in [(1, 0), (0, 0xa5)] {
        let (status, size, buffer) = string(context, Some(c"SUPPRESSCLASSLIST"), capacity);
        assert_eq!(
            (status, size, &buffer[..2]),
            (0x3a, 0, &[expected, 0xa5][..])
        );
    }
    let (status, size, buffer) = string(context, Some(c"SuppressClassList"), 32);
    assert_eq!((status, size, &buffer[..5]), (0, 5, &b"90f1\0"[..]));
    let (status, size, buffer) = string(context, None, 7);
    assert_eq!((status, size, buffer[0]), (0x1f, 7, 0xa5));

    put(context, true, c"zero", 3, &[]);
    let (status, size, buffer) = string(context, Some(c"zero"), 32);
    assert_eq!((status, size, buffer[0]), (0, 0, 0));
    #[cfg(target_pointer_width = "64")]
    assert_eq!(
        unsafe {
            write(
                context,
                true,
                c"huge".as_ptr(),
                3,
                buffer.as_ptr().cast(),
                0x1_0000_0000,
            )
        },
        -22
    );

    host::override_process(false);
    let mut size = 32;
    let mut buffer = [0xa5_u8; 32];
    let (mut status, mut value) = (0xdead, 0x12345678);
    assert_eq!(
        unsafe {
            read_string(
                context,
                c"zero".as_ptr(),
                &mut status,
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        },
        -11
    );
    assert_eq!((status, size, buffer[0]), (0xdead, 32, 0xa5));
    assert_eq!(unsafe { close(context) }, -11);
    assert_eq!(
        unsafe { read(context, c"key".as_ptr(), &mut status, &mut value) },
        -11
    );
    assert_eq!((status, value), (0xdead, 0x12345678));
    host::override_process(true);
    assert_eq!(unsafe { close(context) }, 0);
    assert_eq!(host::live(), 0);
    host::set_options(None);
    println!("Native registry configuration, scope/type precedence, failure sentinels and cleanup passed");
}
