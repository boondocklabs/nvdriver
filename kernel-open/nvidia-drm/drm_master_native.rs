// SPDX-License-Identifier: MIT

//! Only a task submitting with access to the active root master's exact file
//! can acquire the desktop boost. The task that opens the device may be a
//! broker passing the file to the compositor via SCM_RIGHTS.

use core::{
    ffi::c_void,
    num::{NonZeroU32, NonZeroU64},
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use kernel::{
    bindings as b,
    sync::{new_mutex, Mutex},
    task::Task,
};

type Identity = (NonZeroU32, NonZeroU64);

unsafe extern "Rust" {
    safe fn nv_rs_gpu_nice_set_drm_master(gpu_id: u32, owner: Option<Identity>);
}

pub(super) struct Master(Mutex<Owner>);

struct Owner {
    gpu_id: u32,
    active: *mut b::drm_file,
    verified: Option<Identity>,
    removed: bool,
}

// SAFETY: DRM retains the file through master_drop and postclose. Access to
// the pointer and every RM notification is serialized by the per-device mutex.
unsafe impl Send for Owner {}

impl Owner {
    fn publish(&mut self, next: Option<Identity>) {
        if self.verified != next {
            self.verified = next;
            nv_rs_gpu_nice_set_drm_master(self.gpu_id, next);
        }
    }
}

impl Master {
    /// The device allocation is pinned until its DRM managed release action.
    pub(super) unsafe fn init(slot: *mut Self, gpu_id: u32) {
        let owner = Owner {
            gpu_id,
            active: ptr::null_mut(),
            verified: None,
            removed: false,
        };
        // SAFETY: Registration initializes the slot once before publishing it.
        unsafe { pin_init::raw_init(&raw mut (*slot).0, new_mutex!(owner)) };
    }

    /// DRM keeps file alive until it is dropped or postclosed under this lock.
    pub(super) unsafe fn set(&self, file: *mut b::drm_file) {
        let mut owner = self.0.lock();
        if !owner.removed && owner.active != file {
            owner.active = file;
            owner.publish(None);
        }
    }

    /// Stale closes and drops must not clear a successor's boost or outputs.
    pub(super) fn release(&self, file: *mut b::drm_file) -> bool {
        let mut owner = self.0.lock();
        if owner.removed || (!owner.active.is_null() && owner.active != file) {
            return false;
        }
        owner.active = ptr::null_mut();
        owner.publish(None);
        true
    }

    pub(super) fn retire(&self) {
        let mut owner = self.0.lock();
        owner.removed = true;
        owner.active = ptr::null_mut();
        owner.publish(None);
    }

    pub(super) fn record_commit(&self) {
        let task = Task::current_raw();
        // SAFETY: The running task keeps its own mm and file table stable.
        let files = unsafe { (*task).files };
        if files.is_null() || unsafe { (*task).mm.is_null() } {
            return;
        }
        let Some(identity) = current_identity(task) else {
            return;
        };
        let mut owner = self.0.lock();
        if owner.removed || owner.active.is_null() || owner.verified == Some(identity) {
            return;
        }
        // SAFETY: A postclose cannot reclaim active under this mutex. On
        // initial open DRM sets filp *after* master_set, so defer reading it.
        // iterate_fd compares pointers under files->file_lock and releases
        // that lock before we take the RM node lock in publish().
        unsafe {
            let filp = ptr::read_volatile(&raw const (*owner.active).filp);
            if !filp.is_null() && b::iterate_fd(files, 0, Some(matches_file), filp.cast()) != 0 {
                owner.publish(Some(identity));
            }
        }
    }
}

unsafe extern "C" fn matches_file(target: *const c_void, file: *mut b::file, _: u32) -> i32 {
    i32::from(ptr::eq(target, file.cast()))
}

fn current_identity(task: *mut b::task_struct) -> Option<Identity> {
    // SAFETY: The caller passes current. RCU protects its group leader while
    // we read the same start_boottime RM uses to distinguish PID reuse.
    let (pid, start) = unsafe {
        b::rcu_read_lock();
        let leader = AtomicPtr::from_ptr(&raw mut (*task).group_leader).load(Ordering::Acquire);
        let leader = if leader.is_null() { task } else { leader };
        let values = ((*task).tgid, (*leader).start_boottime);
        b::rcu_read_unlock();
        values
    };
    Some((
        NonZeroU32::new(pid.try_into().ok()?)?,
        NonZeroU64::new(start)?,
    ))
}
