// SPDX-License-Identifier: MIT

//! Rate-limited RMAPI runtime status diagnostics.

use core::mem;
#[cfg(nv_rs_unified)]
use core::pin::Pin;
use kernel::bindings as b;

use super::nv_rs_runtime_engines;

#[cfg(nv_rs_unified)]
kernel::sync::global_lock! {
    // Initialized before the first RM device is made visible.
    unsafe(uninit) static SEEN: SpinLockIrq<[(u32, u32, u32); 128]> = [(0, 0, 0); 128];
}

/// Report each distinct kernel-client failure once. Beyond the fixed table,
/// rate-limit previously unseen failures without hiding already saved ones.
#[cfg(nv_rs_unified)]
pub(crate) fn kernel_status(escape: u32, id: u32, status: u32) {
    let key = (escape, id, status);
    let first = {
        let mut seen = SEEN.lock();
        if seen.contains(&key) {
            return;
        }
        if let Some(slot) = seen.iter_mut().find(|slot| slot.2 == 0) {
            *slot = key;
            true
        } else {
            false
        }
    };
    if !first && limited(5) {
        return;
    }
    let suffix = if first { c" (first time)" } else { c"" };
    // SAFETY: current is alive throughout the call. TASK_COMM_LEN bounds the task name.
    unsafe {
        let task = kernel::task::Task::current_raw();
        b::_printk(
            c"\x014nvidia_rs: kernel RM escape 0x%x (class/cmd 0x%x) by %.*s[%d]: status 0x%x%s\n"
                .as_ptr().cast(),
            escape, id, b::TASK_COMM_LEN as i32, (&raw const (*task).comm).cast::<core::ffi::c_void>(),
            (*task).pid, status, suffix.as_ptr(),
        );
    }
}

static mut LIMITS: [b::ratelimit_state; 7] =
    [const { unsafe { mem::MaybeUninit::zeroed().assume_init() } }; 7];

pub(super) unsafe fn init() {
    unsafe {
        #[cfg(nv_rs_unified)]
        SEEN.init();
        for index in 0..7 {
            let limit = (&raw mut LIMITS).cast::<b::ratelimit_state>().add(index);
            (*limit).interval = b::DEFAULT_RATELIMIT_INTERVAL as i32;
            (*limit).burst = b::DEFAULT_RATELIMIT_BURST as i32;
            if index == 6 {
                (*limit).interval = b::__msecs_to_jiffies(60_000) as i32;
                (*limit).burst = 1;
            }
            #[cfg(CONFIG_DEBUG_SPINLOCK)]
            {
                unsafe extern "C" {
                    fn __raw_spin_lock_init(
                        lock: *mut b::raw_spinlock_t,
                        name: *const kernel::ffi::c_char,
                        key: *mut b::lock_class_key,
                        inner: i16,
                    );
                }
                __raw_spin_lock_init(
                    &raw mut (*limit).lock,
                    c"nv_rs_rmapi_trace".as_ptr().cast(),
                    kernel::static_lock_class!().as_ptr(),
                    b::lockdep_wait_type_LD_WAIT_SPIN as i16,
                );
            }
        }
    }
}

fn limited(index: usize) -> bool {
    unsafe {
        let limit = (&raw mut LIMITS).cast::<b::ratelimit_state>().add(index);
        b::___ratelimit(limit, c"nv_rs_rmapi_ioctl_trace".as_ptr().cast()) == 0
    }
}

unsafe fn word(data: *const u8, offset: usize) -> u32 {
    unsafe { data.add(offset).cast::<u32>().read_unaligned() }
}

unsafe fn qword(data: *const u8, offset: usize) -> u64 {
    unsafe { data.add(offset).cast::<u64>().read_unaligned() }
}

pub(super) fn runtime(command: u32, reply: &[u8], result: i32) {
    let size = reply.len();
    let data = reply.as_ptr();
    // SAFETY: Each arm bounds the highest offset before reading a field.
    unsafe {
        if !nv_rs_runtime_engines() {
            return;
        }
        if result != 0 {
            if !limited(0) {
                b::_printk(
                    c"\x016nvidia_rs: rt RM_ESC cmd=0x%x size=0x%zx rc=%d\n"
                        .as_ptr()
                        .cast(),
                    command,
                    size,
                    result,
                );
            }
            return;
        }
        if let Some((_, id, status)) = failure(command, reply) {
            if sample_unsupported(command, id, status) {
                // Keep these frequent probes out of the normal diagnostic budget.
                if !limited(6) {
                    let task = kernel::task::Task::current_raw();
                    b::_printk(
                        c"\x016nvidia_rs: rt %.*s[%d] RM ioctl=0x%x class/cmd=0x%x status=0x%x\n".as_ptr().cast(),
                        b::TASK_COMM_LEN as i32, (&raw const (*task).comm).cast::<core::ffi::c_void>(),
                        (*task).pid, command, id, status,
                    );
                }
            } else if command == 0x2b {
                if (id, status) != (0x83de, 0x19) && !limited(1) {
                    b::_printk(
                        c"\x016nvidia_rs: rt RM_ALLOC class=0x%x status=0x%x\n"
                            .as_ptr()
                            .cast(),
                        id,
                        status,
                    );
                }
            } else if report_control(id, status, word(data, 24)) && !limited(2) {
                b::_printk(
                    c"\x016nvidia_rs: rt RM_CONTROL cmd=0x%x status=0x%x size=%u\n"
                        .as_ptr()
                        .cast(),
                    id,
                    status,
                    word(data, 24),
                );
            }
            return;
        }
        match command {
            0x4e if size >= 0x38 => {
                let status = word(data, 40);
                if status != 0 && !limited(3) {
                    b::_printk(
                        c"\x016nvidia_rs: rt RM_MAP_MEMORY handle=0x%x off=0x%llx len=0x%llx fl=0x%x status=0x%x\n"
                            .as_ptr()
                            .cast(),
                        word(data, 8), qword(data, 16), qword(data, 24), word(data, 44), status,
                    );
                }
            }
            0x57 if size >= 0x40 => {
                let status = word(data, 56);
                if status != 0 && !limited(4) {
                    b::_printk(
                        c"\x016nvidia_rs: rt RM_MAP_MEMORY_DMA handle=0x%x fl=0x%x off=0x%llx len=0x%llx va=0x%llx status=0x%x\n".as_ptr().cast(),
                        word(data, 12), word(data, 32), qword(data, 16), qword(data, 24), qword(data, 48), status,
                    );
                }
            }
            _ => {}
        }
    }
}

/// Decode only complete reply blocks, including the extended allocation form.
pub(super) fn failure(escape: u32, reply: &[u8]) -> Option<(u32, u32, u32)> {
    let field = |offset: usize| {
        let bytes = reply.get(offset..offset + 4)?;
        Some(u32::from_ne_bytes(bytes.try_into().ok()?))
    };
    let (id, status) = match escape {
        0x2b => (
            field(12)?,
            field(if reply.len() >= 0x30 { 40 } else { 28 })?,
        ),
        0x2a => (field(8)?, field(28)?),
        0x4a if reply.len() >= 0xb8 => (field(8)?, field(0x14)?),
        _ => return None,
    };
    (status != 0).then_some((field(0)?, id, status))
}

fn sample_unsupported(command: u32, id: u32, status: u32) -> bool {
    status == 0x56 && matches!((command, id),
        (0x2b, 0xc639 | 0xc640) | (0x2a, 0x2080_a61d | 0x2080_852f))
}

fn report_control(id: u32, status: u32, size: u32) -> bool {
    !matches!(
        (id, status, size),
        (0x2080182a | 0x00de0001 | 0x2080a637 | 0x20808165, _, _)
            | (0x215, 0x1f, 128)
            | (0x2080012f | 0x20808546, 0x56, _)
            | (0x90960101 | 0x90960102 | 0x90960104 | 0x90960105, 0x80, _)
    )
}
