// SPDX-License-Identifier: MIT

//! RM kernel operation packets sent by the standalone modeset module.

use core::{
    ffi::c_void,
    mem::{offset_of, size_of},
    ptr,
};

const FREE: u32 = 0x00;
const ALLOC: u32 = 0x15;
const CONTROL: u32 = 0x36;
const DUP_OBJECT: u32 = 0x37;
const INITIAL_STATUS: u32 = 0xffff;

unsafe extern "C" {
    fn nv_rs_modeset_op(stack: *mut c_void, command: *mut c_void);
}

#[repr(C)]
struct Alloc {
    op: u32,
    reserved: u32,
    root: u32,
    parent: u32,
    handle: u32,
    class: u32,
    params: u64,
    rights: u64,
    size: u32,
    flags: u32,
    status: u32,
    tail: u32,
}

impl Alloc {
    fn execute(&mut self) -> u32 {
        unsafe { nv_rs_modeset_op(ptr::null_mut(), (self as *mut Self).cast()) };
        self.status
    }
}

#[repr(C)]
struct Control {
    op: u32,
    reserved: u32,
    client: u32,
    object: u32,
    command: u32,
    flags: u32,
    params: u64,
    size: u32,
    status: u32,
}

#[repr(C)]
struct Free {
    op: u32,
    reserved: u32,
    root: u32,
    parent: u32,
    handle: u32,
    status: u32,
}

#[repr(C)]
struct Duplicate {
    op: u32,
    reserved: u32,
    client: u32,
    parent: u32,
    handle: u32,
    source_client: u32,
    source_handle: u32,
    flags: u32,
    status: u32,
    tail: u32,
}

const _: () = {
    assert!(size_of::<Alloc>() == 56 && offset_of!(Alloc, status) == 48);
    assert!(size_of::<Control>() == 40 && offset_of!(Control, status) == 36);
    assert!(size_of::<Free>() == 24 && offset_of!(Free, status) == 20);
    assert!(size_of::<Duplicate>() == 40 && offset_of!(Duplicate, status) == 32);
};

#[no_mangle]
unsafe extern "C" fn kms_rm_alloc_root(out_client: *mut u32) -> u32 {
    let mut packet = Alloc {
        op: ALLOC,
        reserved: 0,
        root: 0,
        parent: 0,
        handle: 0,
        class: 0,
        params: 0,
        rights: 0,
        size: 0,
        flags: 0,
        status: INITIAL_STATUS,
        tail: 0,
    };
    let status = packet.execute();
    if status == 0 && !out_client.is_null() {
        let client = if packet.handle == 0 {
            packet.root
        } else {
            packet.handle
        };
        unsafe { out_client.write(client) };
    }
    status
}

#[no_mangle]
extern "C" fn kms_rm_alloc_sized(
    root: u32,
    parent: u32,
    handle: u32,
    class: u32,
    params: *mut c_void,
    size: u32,
) -> u32 {
    let mut packet = Alloc {
        op: ALLOC,
        reserved: 0,
        root,
        parent,
        handle,
        class,
        params: params as u64,
        rights: 0,
        size,
        flags: 0,
        status: INITIAL_STATUS,
        tail: 0,
    };
    packet.execute()
}

#[no_mangle]
extern "C" fn kms_rm_alloc(
    root: u32,
    parent: u32,
    handle: u32,
    class: u32,
    params: *mut c_void,
) -> u32 {
    kms_rm_alloc_sized(root, parent, handle, class, params, 0)
}

#[no_mangle]
extern "C" fn kms_rm_control(
    client: u32,
    object: u32,
    command: u32,
    params: *mut c_void,
    size: u32,
) -> u32 {
    let mut packet = Control {
        op: CONTROL,
        reserved: 0,
        client,
        object,
        command,
        flags: 0,
        params: params as u64,
        size,
        status: INITIAL_STATUS,
    };
    unsafe { nv_rs_modeset_op(ptr::null_mut(), (&raw mut packet).cast()) };
    packet.status
}

#[no_mangle]
extern "C" fn kms_rm_free(root: u32, parent: u32, handle: u32) -> bool {
    let mut packet = Free {
        op: FREE,
        reserved: 0,
        root,
        parent,
        handle,
        status: INITIAL_STATUS,
    };
    unsafe { nv_rs_modeset_op(ptr::null_mut(), (&raw mut packet).cast()) };
    // NV_ERR_OBJECT_NOT_FOUND means the object has already gone away.
    if !matches!(packet.status, 0 | 0x57) {
        crate::trace::failure(crate::trace::Failure::RmFree, i64::from(packet.status), 0);
        // SAFETY: the log site name is a static NUL-terminated string.
        if unsafe { kernel::bindings::__printk_ratelimit(c"nvidia_rs_modeset".as_ptr().cast()) } != 0 {
            kernel::pr_warn!("RM free of {:#x} under {:#x} failed with {:#x}\n",
            handle, parent, packet.status);
        }
        return false;
    }
    true
}

#[no_mangle]
extern "C" fn kms_rm_dup(
    client: u32,
    parent: u32,
    handle: u32,
    source_client: u32,
    source_handle: u32,
    flags: u32,
) -> u32 {
    let mut packet = Duplicate {
        op: DUP_OBJECT,
        reserved: 0,
        client,
        parent,
        handle,
        source_client,
        source_handle,
        flags,
        status: INITIAL_STATUS,
        tail: 0,
    };
    unsafe { nv_rs_modeset_op(ptr::null_mut(), (&raw mut packet).cast()) };
    packet.status
}
