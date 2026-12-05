// SPDX-License-Identifier: MIT

//! Sleepable host lock for the software-manager ABI fixtures.

use std::{
    cell::RefCell,
    sync::{Mutex, MutexGuard},
};

static MANAGER: Mutex<()> = Mutex::new(());
thread_local! {
    static GUARD: RefCell<Option<MutexGuard<'static, ()>>> = const { RefCell::new(None) };
}

unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
}

pub(crate) fn held() -> bool {
    GUARD.with(|slot| slot.borrow().is_some())
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_software_manager_lock() -> i32 {
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -11;
    }
    if held() {
        return -35;
    }
    let guard = MANAGER.lock().unwrap();
    GUARD.with(|slot| *slot.borrow_mut() = Some(guard));
    0
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_software_manager_unlock() {
    GUARD.with(|slot| drop(slot.borrow_mut().take()));
}
