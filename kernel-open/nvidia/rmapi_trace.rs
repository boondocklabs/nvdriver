// SPDX-License-Identifier: MIT

//! Rate-limited RMAPI runtime status diagnostics.

use core::mem;
use kernel::bindings as b;

use super::nv_rs_runtime_engines;

static mut LIMITS: [b::ratelimit_state; 5] =
    [const { unsafe { mem::MaybeUninit::zeroed().assume_init() } }; 5];

pub(super) unsafe fn init() {
    unsafe {
        for index in 0..5 {
            let limit = (&raw mut LIMITS).cast::<b::ratelimit_state>().add(index);
            (*limit).interval = b::DEFAULT_RATELIMIT_INTERVAL as i32;
            (*limit).burst = b::DEFAULT_RATELIMIT_BURST as i32;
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

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_ioctl_trace(
    command: u32,
    data: *const u8,
    size: usize,
    result: i32,
) {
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
        match command {
            0x2b if size >= 0x20 => {
                let class = word(data, 12);
                let status = word(data, if size >= 0x30 { 40 } else { 28 });
                // The repeated GT200_DEBUGGER probe should not consume the alloc log budget.
                if status != 0 && (class, status) != (0x83de, 0x19) && !limited(1) {
                    b::_printk(
                        c"\x016nvidia_rs: rt RM_ALLOC class=0x%x status=0x%x\n"
                            .as_ptr()
                            .cast(),
                        class,
                        status,
                    );
                }
            }
            0x2a if size >= 0x20 => {
                let control = word(data, 8);
                let status = word(data, 28);
                if status != 0
                    && !matches!(control, 0x2080182a | 0x00de0001 | 0x2080a637 | 0x20808165)
                    && !limited(2)
                {
                    b::_printk(
                        c"\x016nvidia_rs: rt RM_CONTROL cmd=0x%x status=0x%x\n"
                            .as_ptr()
                            .cast(),
                        control,
                        status,
                    );
                }
            }
            0x4e if size >= 0x38 => {
                let status = word(data, 40);
                if status != 0 && !limited(3) {
                    b::_printk(
                        c"\x016nvidia_rs: rt RM_MAP_MEMORY handle=0x%x status=0x%x\n"
                            .as_ptr()
                            .cast(),
                        word(data, 8),
                        status,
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
