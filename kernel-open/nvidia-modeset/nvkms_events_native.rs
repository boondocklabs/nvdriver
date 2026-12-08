// SPDX-License-Identifier: MIT

//! Standalone display discovery and one-shot NVKMS event files.

use super::*;

#[cfg(nv_rs_modeset_unified)]
pub(super) type Display = crate::modeset_hw_commit_native::backend::StandaloneDisplay;

#[cfg(not(nv_rs_modeset_unified))]
#[repr(C)]
pub(super) struct Display {
    _private: [u8; 0],
}

unsafe extern "C" {
    pub(super) fn kms_standalone_open(instance: u32, heads: *mut u32) -> *mut Display;
    pub(super) fn kms_standalone_close(display: *mut Display);
    fn kms_standalone_query_display(display: *mut Display, reply: *mut u32) -> i32;
    fn kms_standalone_arm_vblank(
        display: *mut Display,
        head: u32,
        event: *mut core::ffi::c_void,
    ) -> i32;
    fn nv_rs_nvkms_validate_notify_vblank(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_clear_unicast_event(address: u64, size: u32, event: i32) -> i32;
}

pub(super) fn query_display(file: &File, request: &Request) -> Status {
    request.exact(172)?;
    let [handle, display] = request.read::<[u32; 2]>()?;
    let mut reply = [0u32; 41];
    file.with_state(|state| {
        let device = state.device(handle).ok_or(EINVAL)?;
        if device.display.is_null() || display != 1 {
            return Err(EINVAL);
        }
        check(unsafe {
            nv_rs_nvkms_validate_query_disp(request.address, request.size, 1, display, 1)
        })?;
        check(unsafe { kms_standalone_query_display(device.display, reply.as_mut_ptr()) })
    })?;
    for (word, bytes) in reply[21..27]
        .iter_mut()
        .zip(b"NVIDIA Clean-Room KMS\0\0\0".chunks_exact(4))
    {
        *word = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
    request.write(8, &reply)
}

pub(super) fn notify(file: &File, request: &Request) -> Status {
    request.exact(20)?;
    let [handle, display, head, fd] = request.read::<[u32; 4]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_notify_vblank(request.address, request.size, handle, display, head)
    })?;
    let get_device = |state: &State| {
        let slot = state.device(handle).ok_or(EINVAL)?;
        if slot.display.is_null() || display != 1 || head >= slot.heads {
            return Err(EINVAL);
        }
        Ok(slot)
    };
    file.with_state(|state| get_device(state))?;
    let event = surface::ModesetFd::get(fd as i32)?;
    if !matches!(
        event.data().role.load(Ordering::Acquire),
        FRESH | UNICAST_EVENT
    ) {
        return Err(EINVAL);
    }
    // Copy the reply before assigning the descriptor role or queuing a waiter.
    request.write(16, &0u32)?;
    let reference = event.into_raw();
    let result = file.with_state(|state| {
        let slot = get_device(state)?;
        check(unsafe { kms_standalone_arm_vblank(slot.display, head, reference.cast()) })
    });
    if result.is_err() {
        unsafe { bindings::fput(reference) };
    }
    result
}

pub(super) fn clear(request: &Request) -> Status {
    request.exact(8)?;
    let fd = request.read::<i32>()?;
    check(unsafe { nv_rs_nvkms_validate_clear_unicast_event(request.address, request.size, fd) })?;
    let event = surface::ModesetFd::get(fd)?;
    let event = event.data();
    if event.role.load(Ordering::Acquire) != UNICAST_EVENT {
        return Err(EINVAL);
    }
    event.event_pending.store(false, Ordering::SeqCst);
    request.write(4, &0u32)
}

#[no_mangle]
unsafe extern "C" fn nv_rs_nvkms_arm_unicast(raw: *mut core::ffi::c_void) -> i32 {
    let raw = raw.cast::<bindings::file>();
    let file = unsafe { &*(*raw).private_data.cast::<File>() };
    match file
        .role
        .compare_exchange(FRESH, UNICAST_EVENT, Ordering::AcqRel, Ordering::Acquire)
    {
        Ok(_) | Err(UNICAST_EVENT) => 0,
        Err(_) => EINVAL,
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_nvkms_signal_unicast(raw: *mut core::ffi::c_void) {
    let raw = raw.cast::<bindings::file>();
    let file = unsafe { &*(*raw).private_data.cast::<File>() };
    file.event_pending.store(true, Ordering::SeqCst);
    unsafe {
        bindings::__wake_up(
            file.event_wait.get(),
            bindings::TASK_INTERRUPTIBLE,
            0,
            ptr::null_mut(),
        )
    };
}
