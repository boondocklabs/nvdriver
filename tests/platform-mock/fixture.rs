// SPDX-License-Identifier: MIT

use core::{
    cell::{Cell, UnsafeCell},
    ffi::c_void,
    ptr,
};

mod host;

#[path = "../../kernel-open/nvidia/platform_driver_native.rs"]
mod platform;

#[path = "../../kernel-open/nvidia/rmapi_platform_mmap.rs"]
mod rmapi_platform_mmap;

const MAX_GPUS: usize = 32;

struct Node {
    live: bool,
    generation: u32,
    pdev: *mut c_void,
    device: *mut c_void,
}

thread_local! {
    static NODE: UnsafeCell<Node> = const { UnsafeCell::new(Node {
        live: false, generation: 0, pdev: ptr::null_mut(), device: ptr::null_mut(),
    }) };
    static NODE_LOCK: Cell<bool> = const { Cell::new(false) };
}

fn gpu_node(minor: usize) -> *const Node {
    assert_eq!(minor, 0);
    assert!(NODE_LOCK.get());
    NODE.with(UnsafeCell::get)
}

fn publish(live: bool, generation: u32) {
    let _guard = rmapi_device_state::DeviceLock::lock();
    NODE.with(|node| unsafe {
        (*node.get()).live = live;
        (*node.get()).generation = generation;
        (*node.get()).device = ptr::dangling_mut();
    });
}

mod rmapi_device_state {
    pub(super) struct DeviceLock;

    impl DeviceLock {
        pub(super) fn lock() -> Self {
            assert!(!super::NODE_LOCK.replace(true));
            Self
        }
    }

    impl Drop for DeviceLock {
        fn drop(&mut self) {
            assert!(super::NODE_LOCK.replace(false));
        }
    }
}
