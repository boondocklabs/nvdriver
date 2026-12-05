// SPDX-License-Identifier: MIT

//! Host serialization for the GPU registry ABI.

use std::{
    cell::RefCell,
    sync::{Mutex, MutexGuard},
};

static REGISTRY: Mutex<()> = Mutex::new(());
thread_local! {
    static GUARD: RefCell<Option<MutexGuard<'static, ()>>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_registry_lock() -> usize {
    assert!(GUARD.with(|slot| slot.borrow().is_none()));
    let guard = REGISTRY.lock().unwrap();
    GUARD.with(|slot| *slot.borrow_mut() = Some(guard));
    0
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_registry_unlock(flags: usize) {
    assert_eq!(flags, 0);
    let guard = GUARD.with(|slot| slot.borrow_mut().take()).unwrap();
    drop(guard);
}
