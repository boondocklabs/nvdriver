// SPDX-License-Identifier: MIT

//! RMAPI thread-group identity, priority and credential snapshots.

use core::{
    ffi::c_void,
    mem::offset_of,
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use kernel::{bindings as b, task::Task};

const EINVAL: i32 = -(b::EINVAL as i32);
const ESRCH: i32 = -(b::ESRCH as i32);

struct Rcu;

impl Rcu {
    fn new() -> Self {
        unsafe { b::rcu_read_lock() };
        Self
    }
}

impl Drop for Rcu {
    fn drop(&mut self) {
        unsafe { b::rcu_read_unlock() };
    }
}

/// Keep a stable thread-group identity while userspace observes a build-version reply.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_current_tgid(retain: bool) -> *mut c_void {
    let task = Task::current_raw();
    if retain {
        unsafe { b::get_task_pid(task, b::pid_type_PIDTYPE_TGID).cast() }
    } else {
        unsafe { (*current_leader(task)).thread_pid.cast() }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_tgid_alive(tgid: *mut c_void) -> bool {
    if tgid.is_null() {
        return false;
    }
    let _rcu = Rcu::new();
    unsafe { !b::pid_task(tgid.cast(), b::pid_type_PIDTYPE_TGID).is_null() }
}

unsafe fn rcu_pointer<T>(pointer: *const *mut T) -> *mut T {
    // These fields are Linux RCU-published pointers. The read-side section
    // prevents reclamation while we sample the referenced task or list node.
    unsafe { AtomicPtr::from_ptr(pointer.cast_mut()) }.load(Ordering::Acquire)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_live_tg_thread(
    leader: *mut b::task_struct,
) -> *mut b::task_struct {
    // The caller holds rcu_read_lock().
    unsafe {
        if leader.is_null() || ptr::read_volatile(&raw const (*leader).thread_pid).is_null() {
            return ptr::null_mut();
        }
        if ptr::read_volatile(&raw const (*leader).exit_state) == 0 {
            return leader;
        }
        let signal = rcu_pointer(&raw const (*leader).signal);
        if signal.is_null() {
            return ptr::null_mut();
        }
        let head = &raw mut (*signal).thread_head;
        let mut node = rcu_pointer(&raw const (*head).next);
        while node != head {
            let thread = node
                .byte_sub(offset_of!(b::task_struct, thread_node))
                .cast::<b::task_struct>();
            if ptr::read_volatile(&raw const (*thread).exit_state) == 0 {
                return thread;
            }
            node = rcu_pointer(&raw const (*node).next);
        }
        ptr::null_mut()
    }
}

unsafe fn credentials(task: *mut b::task_struct) -> *const b::cred {
    unsafe { rcu_pointer::<b::cred>((&raw const (*task).real_cred).cast()).cast_const() }
}

unsafe fn is_desktop_capable(cred: *const b::cred) -> bool {
    const DESKTOP: u64 = (1 << b::CAP_SYS_NICE) | (1 << b::CAP_SYS_ADMIN);
    unsafe {
        !cred.is_null()
            && (*cred).user_ns == &raw mut b::init_user_ns
            && (*cred).cap_effective.val & DESKTOP != 0
    }
}

unsafe fn nice(task: *mut b::task_struct) -> i32 {
    unsafe {
        ptr::read_volatile(&raw const (*task).static_prio).wrapping_sub(b::DEFAULT_PRIO as i32)
    }
}

unsafe fn uid(cred: *const b::cred, effective: bool) -> u32 {
    if cred.is_null() {
        return u32::MAX;
    }
    unsafe {
        let raw = if effective { (*cred).euid } else { (*cred).uid };
        b::from_kuid_munged(&raw mut b::init_user_ns, raw)
    }
}

unsafe fn command(task: *mut b::task_struct, output: *mut u8, len: usize) {
    if output.is_null() || len == 0 {
        return;
    }
    unsafe {
        let count = (len - 1).min(b::TASK_COMM_LEN as usize - 1);
        let lock = &raw mut (*task).alloc_lock;
        b::spin_lock(lock);
        #[cfg(nv_rs_unified)]
        crate::mem_ops_native::copy_bytes(output, (&raw const (*task).comm).cast(), count);
        #[cfg(not(nv_rs_unified))]
        ptr::copy_nonoverlapping((&raw const (*task).comm).cast::<u8>(), output, count);
        b::spin_unlock(lock);
        output.add(count).write(0);
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_sample_tg_meta_rcu(
    leader: *mut b::task_struct,
    start: *mut u64,
    nice_out: *mut i32,
    uid_out: *mut u32,
    euid_out: *mut u32,
    comm: *mut u8,
    len: usize,
    desktop: *mut bool,
) -> bool {
    unsafe {
        let live = nv_rs_live_tg_thread(leader);
        if live.is_null() {
            return false;
        }
        let cred = credentials(live);
        if !start.is_null() {
            start.write((*leader).start_boottime);
        }
        if !nice_out.is_null() {
            nice_out.write(nice(live));
        }
        if !uid_out.is_null() {
            uid_out.write(uid(cred, false));
        }
        if !euid_out.is_null() {
            euid_out.write(uid(cred, true));
        }
        if !desktop.is_null() {
            desktop.write(is_desktop_capable(cred));
        }
        command(live, comm, len);
        true
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_pid_info(
    pid: u32,
    start: *mut u64,
    nice: *mut i32,
    uid: *mut u32,
    euid: *mut u32,
    comm: *mut u8,
    len: usize,
    desktop: *mut bool,
) -> i32 {
    if pid == 0 {
        return EINVAL;
    }
    let _rcu = Rcu::new();
    unsafe {
        let pid = b::find_pid_ns(pid as i32, &raw mut b::init_pid_ns);
        if pid.is_null() {
            return ESRCH;
        }
        let leader = b::pid_task(pid, b::pid_type_PIDTYPE_TGID);
        if nv_rs_sample_tg_meta_rcu(leader, start, nice, uid, euid, comm, len, desktop) {
            0
        } else {
            ESRCH
        }
    }
}

unsafe fn current_leader(current: *mut b::task_struct) -> *mut b::task_struct {
    let leader = unsafe { rcu_pointer(&raw const (*current).group_leader) };
    if leader.is_null() {
        current
    } else {
        leader
    }
}

fn sample_current<T>(sample: impl FnOnce(*mut b::task_struct) -> T) -> T {
    let _rcu = Rcu::new();
    let current = Task::current_raw();
    let leader = unsafe { current_leader(current) };
    let live = unsafe { nv_rs_live_tg_thread(leader) };
    sample(if live.is_null() { current } else { live })
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_current_tgid() -> u32 {
    unsafe { (*Task::current_raw()).tgid as u32 }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_current_start_time() -> u64 {
    let _rcu = Rcu::new();
    unsafe { (*current_leader(Task::current_raw())).start_boottime }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_os_capable_nice() -> bool {
    unsafe { b::capable(b::CAP_SYS_NICE as i32) }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_current_has_desktop_cap() -> bool {
    sample_current(|live| unsafe { is_desktop_capable(credentials(live)) })
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_current_nice() -> i32 {
    sample_current(|live| unsafe { nice(live) })
}

/// RM client security tokens use the effective kernel UID, before namespace mapping.
#[cfg(nv_rs_unified)]
pub(crate) fn current_euid() -> u32 {
    let _rcu = Rcu::new();
    // SAFETY: current is live and RCU protects its subjective credentials.
    // An override can differ from real_cred and from the group leader.
    unsafe {
        let cred = rcu_pointer::<b::cred>((&raw const (*Task::current_raw()).cred).cast());
        cred.as_ref().map_or(u32::MAX, |cred| cred.euid.val)
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_current_uid() -> u32 {
    current_uid()
}

pub(crate) fn current_uid() -> u32 {
    sample_current(|live| unsafe { uid(credentials(live), false) })
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_current_comm(output: *mut u8, len: usize) {
    if output.is_null() || len == 0 {
        return;
    }
    #[cfg(nv_rs_unified)]
    unsafe {
        crate::mem_ops_native::fill_bytes(output, 0, len)
    };
    #[cfg(not(nv_rs_unified))]
    unsafe {
        output.write_bytes(0, len)
    };
    sample_current(|live| unsafe { command(live, output, len) });
}

// The caller holds RCU and has resolved a TID without a TGID entry.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_sample_tid_meta_rcu(
    task: *mut b::task_struct,
    pid: *mut u32,
    start: *mut u64,
    nice_out: *mut i32,
    uid_out: *mut u32,
    euid_out: *mut u32,
    comm: *mut u8,
    len: usize,
    desktop: *mut bool,
) -> bool {
    unsafe {
        if task.is_null() || ptr::read_volatile(&raw const (*task).exit_state) != 0 {
            return false;
        }
        let mut leader = rcu_pointer(&raw const (*task).group_leader);
        if leader.is_null() || ptr::read_volatile(&raw const (*leader).thread_pid).is_null() {
            leader = task;
        }
        let cred = credentials(task);
        pid.write((*leader).tgid as u32);
        start.write((*leader).start_boottime);
        nice_out.write(nice(task));
        uid_out.write(uid(cred, false));
        euid_out.write(uid(cred, true));
        desktop.write(is_desktop_capable(cred));
        command(task, comm, len);
        true
    }
}

/// Translate an initial-namespace task ID into the caller's PID namespace.
pub(crate) fn namespace_pid(pid: u32) -> u32 {
    let Ok(pid) = i32::try_from(pid) else {
        return 0;
    };
    if pid == 0 {
        return 0;
    }
    let _guard = Rcu::new();
    unsafe {
        let target = b::find_pid_ns(pid, &raw mut b::init_pid_ns);
        if target.is_null() {
            return 0;
        }
        b::pid_vnr(target).max(0) as u32
    }
}

/// One kernel PID reference for a firmware client. Keeping the object alive
/// prevents a later user of the same numeric TGID from inheriting its samples.
pub(crate) struct ProcessRef(ptr::NonNull<b::pid>);

impl ProcessRef {
    pub(crate) fn retain(tgid: u32) -> Option<Self> {
        let nr = i32::try_from(tgid).ok().filter(|&n| n > 0)?;
        let _guard = Rcu::new();
        // SAFETY: RCU protects the namespace lookup and group leader until
        // get_task_pid obtains the independent reference owned by Self.
        unsafe {
            let current = Task::current_raw();
            let task = if (*current).tgid == nr {
                current
            } else {
                let id = ptr::NonNull::new(b::find_pid_ns(nr, &raw mut b::init_pid_ns))?;
                ptr::NonNull::new(b::pid_task(id.as_ptr(), b::pid_type_PIDTYPE_TGID))?.as_ptr()
            };
            ptr::NonNull::new(b::get_task_pid(task, b::pid_type_PIDTYPE_TGID)).map(Self)
        }
    }

    pub(crate) fn visible_number(&self) -> u32 {
        // SAFETY: the reference is retained until Drop.
        unsafe { b::pid_vnr(self.0.as_ptr()).max(0) as u32 }
    }
}

impl Drop for ProcessRef {
    fn drop(&mut self) {
        // SAFETY: the single reference from get_task_pid cannot be copied.
        unsafe { b::put_pid(self.0.as_ptr()) }
    }
}

pub(crate) fn in_init_pid_namespace() -> bool {
    // SAFETY: current is live and the initial namespace is static.
    unsafe { b::task_active_pid_ns(Task::current_raw()) == &raw mut b::init_pid_ns }
}
