// SPDX-License-Identifier: MIT

//! GPU priority policy and process controls in procfs.

use core::{
    ffi::{c_void, CStr},
    mem, ptr, slice,
};
use kernel::{bindings as b, ffi::c_char, task::Task};

use super::{rmapi_nice, NodeLock, EFAULT, EINVAL, ENOMEM};

const ENODEV: i32 = -(b::ENODEV as i32);
const ESRCH: i32 = -(b::ESRCH as i32);
const EPERM: i32 = -(b::EPERM as i32);
const EACCES: i32 = -(b::EACCES as i32);

#[cfg(nv_rs_unified)]
type Row = crate::rmapi_node::GpuNiceRow;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct Row {
    pid: u32,
    uid: u32,
    linux_nice: i32,
    gpu_nice: i32,
    timeslice_us: u64,
    start_time: u64,
    gr_tsgs: u16,
    ce_tsgs: u16,
    other_tsgs: u16,
    has_override: u8,
    is_desktop: u8,
    class_id: u8,
    interleave: u8,
    gfx_preempt: u8,
    compute_preempt: u8,
    comm: [u8; 16],
    interleave_fallback: u8,
    ambiguous_pid: u8,
    pad: [u8; 2],
}
const _: () = assert!(mem::size_of::<Row>() == 64);

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_nice_auto: i32;
    static mut nv_rs_rmapi_desktop_boost: i32;
    fn __seq_puts(file: *mut b::seq_file, text: *const c_char);
    fn nv_rs_gpu_nice_get_policy(
        state: *mut c_void,
        auto: *mut u32,
        desktop: *mut u32,
        preempt: *mut u32,
        pids: *mut u32,
        tsgs: *mut u32,
    );
    fn nv_rs_gpu_nice_refresh_fallbacks(state: *mut c_void);
    fn nv_rs_gpu_nice_get_row(state: *mut c_void, index: u32, row: *mut Row) -> i32;
    fn nv_rs_gpu_nice_copy_custom_comms(state: *mut c_void, out: *mut u8, size: usize) -> usize;
    fn nv_rs_gpu_nice_has_tracked(state: *mut c_void) -> bool;
    fn nv_rs_gpu_nice_query_pid(
        state: *mut c_void,
        pid: u32,
        start: u64,
        uid: *mut u32,
        effective: *mut i32,
        linux: *mut i32,
        override_set: *mut u8,
    ) -> i32;
    fn nv_rs_gpu_nice_preview_nice(
        state: *mut c_void,
        pid: u32,
        start: u64,
        linux_nice: i32,
        comm: *const u8,
        length: usize,
        capable: bool,
        ignore_override: bool,
    ) -> i32;
    fn nv_rs_gpu_nice_set_pid(
        state: *mut c_void,
        pid: u32,
        start: u64,
        uid: u32,
        comm: *const u8,
        length: usize,
        desktop_cap: i32,
        linux_nice: i32,
        value: i32,
        clear: bool,
        desktop: i32,
    ) -> i32;
    fn nv_rs_gpu_nice_set_policy(
        state: *mut c_void,
        auto: i32,
        desktop: i32,
        preempt: i32,
        drain: bool,
    ) -> i32;
    fn nv_rs_gpu_nice_desktop_comm(
        state: *mut c_void,
        add: bool,
        name: *const u8,
        len: usize,
    ) -> i32;
    fn nv_rs_live_tg_thread(leader: *mut b::task_struct) -> *mut b::task_struct;
    fn nv_rs_sample_tg_meta_rcu(
        leader: *mut b::task_struct,
        start: *mut u64,
        nice: *mut i32,
        uid: *mut u32,
        euid: *mut u32,
        comm: *mut u8,
        len: usize,
        desktop: *mut bool,
    ) -> bool;
    fn nv_rs_sample_tid_meta_rcu(
        task: *mut b::task_struct,
        pid: *mut u32,
        start: *mut u64,
        nice: *mut i32,
        uid: *mut u32,
        euid: *mut u32,
        comm: *mut u8,
        len: usize,
        desktop: *mut bool,
    ) -> bool;
    fn nv_rs_pid_info(
        pid: u32,
        start: *mut u64,
        nice: *mut i32,
        uid: *mut u32,
        euid: *mut u32,
        comm: *mut u8,
        len: usize,
        trusted: *mut bool,
    ) -> i32;
}

fn text(s: &CStr) -> *const c_char {
    s.as_ptr().cast()
}

struct Rcu;

impl Rcu {
    fn lock() -> Self {
        unsafe { b::rcu_read_lock() };
        Self
    }
}

impl Drop for Rcu {
    fn drop(&mut self) {
        unsafe { b::rcu_read_unlock() };
    }
}

fn initial_pid_namespace() -> bool {
    unsafe { b::task_active_pid_ns(Task::current_raw()) == &raw mut b::init_pid_ns }
}

fn visible_pid(row: &Row, in_init: bool) -> Option<(u32, bool)> {
    if in_init && row.start_time == 0 && row.ambiguous_pid == 0 {
        return Some((row.pid, false));
    }
    let _rcu = Rcu::lock();
    let mut live = false;
    let mut number = 0;
    unsafe {
        let pid = b::find_pid_ns(row.pid as i32, &raw mut b::init_pid_ns);
        if !pid.is_null() {
            let leader = b::pid_task(pid, b::pid_type_PIDTYPE_TGID);
            if !leader.is_null() {
                if row.start_time != 0 && (*leader).start_boottime != row.start_time {
                    return None;
                }
                live = !nv_rs_live_tg_thread(leader).is_null();
                if !in_init {
                    number = b::pid_vnr(pid);
                }
            } else {
                let task = b::pid_task(pid, b::pid_type_PIDTYPE_PID);
                if !task.is_null() && ptr::read_volatile(&raw const (*task).exit_state) == 0 {
                    return None;
                }
            }
        }
    }
    if !in_init && number <= 0 {
        return None;
    }
    Some((if in_init { row.pid } else { number as u32 }, live))
}

fn class(value: u8) -> &'static CStr {
    match value {
        0 => c"rt",
        1 => c"desktop",
        2 => c"normal",
        3 => c"bg",
        4 => c"idle",
        _ => c"unknown",
    }
}

fn interleave(value: u8, fallback: u8) -> &'static CStr {
    match (value, fallback != 0) {
        (0, false) => c"LOW",
        (1, false) => c"MED",
        (2, false) => c"HIGH",
        (0, true) => c"LOW/unif",
        (1, true) => c"MED/unif",
        (2, true) => c"HIGH/unif",
        (_, false) => c"?",
        (_, true) => c"?/unif",
    }
}

fn preempt(gfx: u8, compute: u8) -> &'static CStr {
    match (gfx != 0, compute) {
        (false, 0) => c"WFI",
        (false, 2) => c"WFI/CILP",
        (false, _) => c"WFI/CTA",
        (true, 1) => c"GFXP/CTA",
        (true, 2) => c"GFXP/CILP",
        (true, _) => c"GFXP/WFI",
    }
}

fn escape_command(command: &[u8; 16]) -> [u8; 64] {
    fn digit(value: u8) -> u8 {
        if value < 10 {
            b'0'.wrapping_add(value)
        } else {
            b'a'.wrapping_add(value & 15).wrapping_sub(10)
        }
    }
    let mut output = [0; 64];
    let mut index = 0usize;
    for byte in command.iter().copied().take_while(|byte| *byte != 0) {
        let escaped = match byte {
            b'\\' => [b'\\', b'\\', 0, 0],
            0..=0x20 | 0x7f..=0xff => [b'\\', b'x', digit(byte >> 4), digit(byte & 15)],
            _ => [byte, 0, 0, 0],
        };
        let length = c_len(&escaped);
        let next = index.wrapping_add(length);
        if next >= output.len() {
            break;
        }
        // Both bounds were validated above and the destination retains its NUL.
        #[cfg(nv_rs_unified)]
        unsafe {
            crate::mem_ops_native::copy_bytes(output.as_mut_ptr().add(index), escaped.as_ptr(), length)
        };
        #[cfg(not(nv_rs_unified))]
        unsafe {
            ptr::copy_nonoverlapping(escaped.as_ptr(), output.as_mut_ptr().add(index), length)
        };
        index = next;
    }
    output
}

fn c_len(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len())
}

unsafe fn print_row(file: *mut b::seq_file, row: &Row, number: u32, live: bool) {
    let mut pid = [0u8; 16];
    let comm = escape_command(&row.comm);
    unsafe {
        let label = if row.ambiguous_pid != 0 && !live {
            text(c"retired")
        } else {
            b::snprintf(pid.as_mut_ptr().cast(), pid.len(), text(c"%u"), number);
            pid.as_ptr().cast()
        };
        let name = if comm[0] == 0 {
            text(c"?")
        } else {
            comm.as_ptr().cast()
        };
        b::seq_printf(
            file,
            text(c"%-7s %-7u %-16s %-10d %-8d %-8s %-8s %-10s %-12llu %-7u %-7u %-7u %-10s %s\n"),
            label,
            row.uid,
            name,
            row.linux_nice,
            row.gpu_nice,
            text(if row.has_override != 0 {
                c"override"
            } else {
                c"auto"
            }),
            text(class(row.class_id)),
            text(interleave(row.interleave, row.interleave_fallback)),
            row.timeslice_us,
            u32::from(row.gr_tsgs),
            u32::from(row.ce_tsgs),
            u32::from(row.other_tsgs),
            text(preempt(row.gfx_preempt, row.compute_preempt)),
            text(if row.is_desktop != 0 { c"yes" } else { c"no" }),
        );
    }
}

unsafe extern "C" fn show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    #[cfg(nv_rs_unified)]
    let _entry = match crate::entry_gate::enter() {
        Ok(entry) => entry,
        Err(error) => return error,
    };
    let lock = NodeLock::uninterruptible();
    let state = lock.state();
    unsafe {
        if state.is_null() {
            __seq_puts(file, text(c"# unavailable\n"));
            return 0;
        }
        let (mut auto, mut desktop, mut preempt, mut pids, mut tsgs) = (1, 1, 1, 0, 0);
        let mut custom = [0u8; 280];
        nv_rs_gpu_nice_refresh_fallbacks(state.cast());
        nv_rs_gpu_nice_get_policy(
            state.cast(),
            &mut auto,
            &mut desktop,
            &mut preempt,
            &mut pids,
            &mut tsgs,
        );
        nv_rs_gpu_nice_copy_custom_comms(state.cast(), custom.as_mut_ptr(), custom.len());
        b::seq_printf(
            file,
            text(c"# policy: auto=%u desktop_boost=%u preempt=%u tracked_pids=%u active_tsgs=%u\n"),
            auto,
            desktop,
            preempt,
            pids,
            tsgs,
        );
        b::seq_printf(
            file,
            text(c"# desktop_comms: builtin=kwin_wayland,kwin_x11,gnome-shell,mutter,Hyprland,sway,Xorg,Xwayland,gamescope,weston,niri,river,labwc,wayfire,picom,compiz,cage,cosmic-comp%s%s\n"),
            text(if custom[0] != 0 { c" custom=" } else { c"" }), custom.as_ptr(),
        );
        __seq_puts(file, text(c"PID     UID     COMM             LINUX_NICE GPU_NICE OVERRIDE CLASS    INTERLEAVE TIMESLICE_US TSGS_GR TSGS_CE TSGS_OTH PREEMPT    DESKTOP\n"));
        let initial = initial_pid_namespace();
        let mut index: u32 = 0;
        let mut row = mem::MaybeUninit::<Row>::uninit();
        while nv_rs_gpu_nice_get_row(state.cast(), index, row.as_mut_ptr()) == 1 {
            let row = &*row.as_ptr();
            if let Some((number, live)) = visible_pid(row, initial) {
                print_row(file, row, number, live);
            }
            index = index.wrapping_add(1);
        }
    }
    0
}

#[derive(Default)]
struct Process {
    pid: u32,
    start: u64,
    nice: i32,
    uid: u32,
    euid: u32,
    capable: bool,
    comm: [u8; 16],
}

impl Process {
    fn resolve(virtual_pid: u32) -> Result<(Self, bool), i32> {
        let _rcu = Rcu::lock();
        let mut process = Self {
            pid: virtual_pid,
            ..Self::default()
        };
        let live = unsafe {
            let pid = b::find_vpid(virtual_pid as i32);
            if pid.is_null() {
                false
            } else {
                let task = b::pid_task(pid, b::pid_type_PIDTYPE_TGID);
                if !task.is_null() {
                    let live = nv_rs_sample_tg_meta_rcu(
                        task,
                        &mut process.start,
                        &mut process.nice,
                        &mut process.uid,
                        &mut process.euid,
                        process.comm.as_mut_ptr(),
                        process.comm.len(),
                        &mut process.capable,
                    );
                    if live {
                        process.pid = (*task).tgid as u32;
                    }
                    live
                } else {
                    let tid = b::pid_task(pid, b::pid_type_PIDTYPE_PID);
                    nv_rs_sample_tid_meta_rcu(
                        tid,
                        &mut process.pid,
                        &mut process.start,
                        &mut process.nice,
                        &mut process.uid,
                        &mut process.euid,
                        process.comm.as_mut_ptr(),
                        process.comm.len(),
                        &mut process.capable,
                    )
                }
            }
        };
        if !live && !initial_pid_namespace() {
            return Err(ESRCH);
        }
        Ok((process, live))
    }

    fn revalidate(&mut self, live: bool, _lock: &NodeLock) -> Result<(), i32> {
        let mut current = Self {
            pid: self.pid,
            ..Self::default()
        };
        let found = unsafe {
            nv_rs_pid_info(
                self.pid,
                &mut current.start,
                &mut current.nice,
                &mut current.uid,
                &mut current.euid,
                current.comm.as_mut_ptr(),
                current.comm.len(),
                &mut current.capable,
            ) == 0
        };
        if !live {
            return if found { Err(ESRCH) } else { Ok(()) };
        }
        if !found || self.start != current.start {
            return Err(ESRCH);
        }
        if self.uid != current.uid || self.euid != current.euid {
            return Err(EPERM);
        }
        *self = current;
        Ok(())
    }
}

struct Override {
    clear: bool,
    desktop: i32,
    value: i32,
}

fn effective_uid(file: *mut b::file) -> u32 {
    unsafe {
        let cred = (*file).f_cred;
        b::from_kuid_munged(&raw mut b::init_user_ns, (*cred).euid)
    }
}

fn privileged(file: *mut b::file) -> bool {
    unsafe {
        b::file_ns_capable(file, &raw mut b::init_user_ns, b::CAP_SYS_NICE as i32)
            || b::file_ns_capable(file, &raw mut b::init_user_ns, b::CAP_SYS_ADMIN as i32)
    }
}

fn finish(lock: NodeLock, result: i32) -> Result<(), i32> {
    let tracked = unsafe { nv_rs_gpu_nice_has_tracked(lock.state().cast()) };
    drop(lock);
    rmapi_nice::nv_rs_gpu_nice_schedule_if_active(tracked);
    if result == 0 {
        Ok(())
    } else {
        Err(result)
    }
}

fn change_pid(file: *mut b::file, pid: u32, change: Override) -> Result<(), i32> {
    let (mut process, live) = Process::resolve(pid)?;
    let uid = effective_uid(file);
    let privileged = privileged(file);
    if change.desktop == 1 && !privileged {
        return Err(EPERM);
    }
    let lock = NodeLock::lock()?;
    let state = lock.state();
    process.revalidate(live, &lock)?;
    unsafe { rmapi_nice::nv_rs_gpu_nice_apply_params_locked(false) };
    let (mut tracked_uid, mut tracked_nice) = (0, 0);
    let tracked = unsafe {
        nv_rs_gpu_nice_query_pid(
            state.cast(),
            process.pid,
            process.start,
            &mut tracked_uid,
            ptr::null_mut(),
            &mut tracked_nice,
            ptr::null_mut(),
        ) != 0
    };
    if !live && !tracked {
        return Err(ESRCH);
    }
    let target = if live { process.uid } else { tracked_uid };
    let (comm, length, capable) = if live {
        (
            process.comm.as_ptr(),
            c_len(&process.comm),
            i32::from(process.capable),
        )
    } else {
        (ptr::null(), 0, -1)
    };
    if !privileged {
        if uid != target && (!live || uid != process.euid) {
            return Err(EPERM);
        }
        let linux = if live { process.nice } else { tracked_nice };
        let preview = |ignore| unsafe {
            nv_rs_gpu_nice_preview_nice(
                state.cast(),
                process.pid,
                process.start,
                linux,
                comm,
                length,
                process.capable,
                ignore,
            )
        };
        let current = preview(false);
        if !change.clear {
            if change.value < current {
                return Err(EACCES);
            }
        } else if tracked && preview(true) < current {
            return Err(EACCES);
        }
    }

    let set = || unsafe {
        nv_rs_gpu_nice_set_pid(
            state.cast(),
            process.pid,
            process.start,
            target,
            comm,
            length,
            capable,
            if live { process.nice } else { tracked_nice },
            change.value,
            change.clear,
            change.desktop,
        )
    };
    let mut result = set();
    if result == ENOMEM {
        unsafe { rmapi_nice::nv_rs_gpu_nice_reap_dead_locked() };
        result = set();
    }
    finish(lock, result)
}

fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn unsigned(token: &[u8]) -> Result<u32, i32> {
    let token = token.strip_suffix(b"\n").unwrap_or(token);
    let digits = token.strip_prefix(b"+").unwrap_or(token);
    if digits.is_empty() {
        return Err(EINVAL);
    }
    digits.iter().try_fold(0u32, |value, digit| {
        if !digit.is_ascii_digit() {
            return Err(EINVAL);
        }
        value
            .checked_mul(10)
            .and_then(|v| v.checked_add(u32::from(digit.wrapping_sub(b'0'))))
            .ok_or(EINVAL)
    })
}

fn override_value(token: &[u8]) -> Result<Override, i32> {
    let (clear, desktop, value) = match token {
        b"auto" => (true, 0, 0),
        b"desktop" => (true, 1, 0),
        _ => {
            let value = if let Some(abs) = token.strip_prefix(b"-") {
                if abs.starts_with(b"+") {
                    return Err(EINVAL);
                }
                i32::try_from(unsigned(abs)?)
                    .map_err(|_| EINVAL)?
                    .wrapping_neg()
            } else {
                i32::try_from(unsigned(token)?).map_err(|_| EINVAL)?
            };
            if !(-20..=19).contains(&value) {
                return Err(EINVAL);
            }
            (false, -1, value)
        }
    };
    Ok(Override {
        clear,
        desktop,
        value,
    })
}

fn run_command(file: *mut b::file, bytes: &[u8]) -> Result<(), i32> {
    let start = bytes
        .iter()
        .position(|byte| !whitespace(*byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !whitespace(*byte))
        .map_or(start, |index| index.wrapping_add(1));
    let content = bytes.get(start..end).ok_or(EINVAL)?;
    if content.is_empty() || content.first() == Some(&b'#') {
        return Ok(());
    }
    let mut words = content.split(|byte| *byte == b' ' || *byte == b'\t');
    let command = words.next().ok_or(EINVAL)?;
    if command == b"pid" {
        let pid = unsigned(words.next().ok_or(EINVAL)?)?;
        let change = override_value(words.next().ok_or(EINVAL)?)?;
        if pid == 0 || words.next().is_some() {
            return Err(EINVAL);
        }
        return change_pid(file, pid, change);
    }
    if !privileged(file) {
        return Err(EPERM);
    }
    match command {
        b"auto" | b"desktop_boost" | b"preempt" => {
            let value = unsigned(words.next().ok_or(EINVAL)?)?;
            if value > 1 || words.next().is_some() {
                return Err(EINVAL);
            }
            let lock = NodeLock::lock()?;
            let value = value as i32;
            let policy = match command {
                b"auto" => {
                    unsafe { ptr::write_volatile(&raw mut nv_rs_rmapi_nice_auto, value) };
                    (value, -1, -1)
                }
                b"desktop_boost" => {
                    unsafe { ptr::write_volatile(&raw mut nv_rs_rmapi_desktop_boost, value) };
                    (-1, value, -1)
                }
                _ => (-1, -1, value),
            };
            let result = unsafe {
                nv_rs_gpu_nice_set_policy(lock.state().cast(), policy.0, policy.1, policy.2, true)
            };
            finish(lock, result)
        }
        b"desktop_comm" => {
            let add = match words.next() {
                Some(b"add") => true,
                Some(b"del") => false,
                _ => return Err(EINVAL),
            };
            let name = words.next().ok_or(EINVAL)?;
            if name.is_empty() || words.next().is_some() {
                return Err(EINVAL);
            }
            let lock = NodeLock::lock()?;
            let result = unsafe {
                nv_rs_gpu_nice_desktop_comm(lock.state().cast(), add, name.as_ptr(), name.len())
            };
            finish(lock, result)
        }
        b"sync" if words.next().is_none() => {
            let lock = NodeLock::lock()?;
            unsafe { rmapi_nice::nv_rs_gpu_nice_sync_all_locked(false) };
            finish(lock, 0)
        }
        _ => Err(EINVAL),
    }
}

unsafe extern "C" fn open(_: *mut b::inode, file: *mut b::file) -> i32 {
    unsafe { b::single_open(file, Some(show), ptr::null_mut()) }
}

unsafe extern "C" fn write(
    file: *mut b::file,
    user: *const c_char,
    count: usize,
    _: *mut b::loff_t,
) -> isize {
    #[cfg(nv_rs_unified)]
    let _entry = match crate::entry_gate::enter() {
        Ok(entry) => entry,
        Err(error) => return error as isize,
    };
    if NodeLock::uninterruptible().state().is_null() {
        return ENODEV as isize;
    }
    if count == 0 {
        return 0;
    }
    let mut buffer = [0u8; 256];
    if count >= buffer.len() {
        return EINVAL as isize;
    }
    unsafe {
        if b::copy_from_user(buffer.as_mut_ptr().cast(), user.cast(), count) != 0 {
            return EFAULT as isize;
        }
        let content = slice::from_raw_parts(buffer.as_ptr(), count);
        if content.iter().any(|byte| *byte == 0) {
            return EINVAL as isize;
        }
        run_command(file, content).map_or_else(|error| error as isize, |_| count as isize)
    }
}

// Linux proc_fs.h layout for the supported Kbuild ABI.
#[repr(C)]
pub(super) struct ProcOps {
    flags: u32,
    open: Option<unsafe extern "C" fn(*mut b::inode, *mut b::file) -> i32>,
    read: Option<unsafe extern "C" fn(*mut b::file, *mut c_char, usize, *mut b::loff_t) -> isize>,
    read_iter: *const c_void,
    write:
        Option<unsafe extern "C" fn(*mut b::file, *const c_char, usize, *mut b::loff_t) -> isize>,
    lseek: Option<unsafe extern "C" fn(*mut b::file, b::loff_t, i32) -> b::loff_t>,
    release: Option<unsafe extern "C" fn(*mut b::inode, *mut b::file) -> i32>,
    poll: *const c_void,
    ioctl: *const c_void,
    #[cfg(CONFIG_COMPAT)]
    compat_ioctl: *const c_void,
    mmap: *const c_void,
    get_unmapped_area: *const c_void,
}

pub(super) static mut OPS: ProcOps = ProcOps {
    flags: 0,
    open: Some(open),
    read: Some(b::seq_read),
    read_iter: ptr::null(),
    write: Some(write),
    lseek: Some(b::seq_lseek),
    release: Some(b::single_release),
    poll: ptr::null(),
    ioctl: ptr::null(),
    #[cfg(CONFIG_COMPAT)]
    compat_ioctl: ptr::null(),
    mmap: ptr::null(),
    get_unmapped_area: ptr::null(),
};
