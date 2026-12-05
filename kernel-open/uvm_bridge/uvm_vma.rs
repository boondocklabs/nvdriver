// SPDX-License-Identifier: MIT
//! Stock UVM's compatibility export for Linux per-VMA write locking.

#[cfg(CONFIG_PER_VMA_LOCK)]
use core::ffi::c_void;

#[cfg(CONFIG_PER_VMA_LOCK)]
use super::uvm_platform::bindings as b;

// Linux's named struct is part of the CFI type even when its contents are
// accessed through generated field offsets.
#[allow(non_camel_case_types)]
#[repr(C)]
struct vm_area_struct {
    opaque: [u8; 0],
}

#[cfg(nv_rs_vma_write_assert)]
#[inline]
unsafe fn assert_mmap_write_locked(mm: *const u8) {
    let field = unsafe { mm.add(b::NV_RS_MMAP_LOCK_CHECK_OFFSET as usize) };
    #[cfg(CONFIG_LOCKDEP)]
    let unlocked = unsafe {
        unsafe extern "C" {
            static debug_locks: i32;
            fn lock_is_held_type(map: *const c_void, read: i32) -> i32;
        }
        (&raw const debug_locks).read_volatile() != 0 && lock_is_held_type(field.cast(), 0) == 0
    };
    #[cfg(all(not(CONFIG_LOCKDEP), CONFIG_PREEMPT_RT))]
    let unlocked = unsafe { field.cast::<u32>().read_volatile() != b::NV_RS_MMAP_WRITER_BIAS };
    #[cfg(all(not(CONFIG_LOCKDEP), not(CONFIG_PREEMPT_RT)))]
    let unlocked =
        unsafe { field.cast::<usize>().read_volatile() & b::NV_RS_MMAP_WRITER_BIT as usize == 0 };
    #[cfg(nv_rs_uvm_warn)]
    if unlocked {
        warn_mmap_write_lock();
    }
    // WARN_ON still evaluates its condition when CONFIG_BUG is disabled.
    #[cfg(not(nv_rs_uvm_warn))]
    let _ = unlocked;
}

#[cfg(all(nv_rs_vma_write_assert, nv_rs_uvm_warn))]
#[cold]
#[inline(never)]
#[allow(binary_asm_labels)] // The kernel supplies the warning label and its references.
fn warn_mmap_write_lock() {
    unsafe { super::uvm_platform::warn_trap!(b::NV_RS_WARN_FLAGS) };
}

#[cfg(nv_rs_vma_legacy_debug)]
#[inline]
unsafe fn assert_mmap_locked(mm: *const u8) {
    let state = unsafe { mm.add(b::NV_RS_MMAP_LOCK_STATE_OFFSET as usize) };
    #[cfg(CONFIG_PREEMPT_RT)]
    let unlocked = unsafe { state.cast::<u32>().read_volatile() == b::NV_RS_MMAP_READER_BIAS };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    let unlocked = unsafe { state.cast::<usize>().read_volatile() == 0 };
    if unlocked {
        unsafe { bug_mmap_unlocked(mm) };
    }
}

#[cfg(nv_rs_vma_legacy_debug)]
#[cold]
#[inline(never)]
#[allow(binary_asm_labels)] // The kernel supplies the BUG label and its references.
unsafe fn bug_mmap_unlocked(mm: *const u8) -> ! {
    unsafe extern "C" {
        fn dump_mm(mm: *const c_void);
    }

    unsafe {
        dump_mm(mm.cast());
        #[cfg(nv_rs_vma_legacy_bug_table)]
        super::uvm_platform::bug_trap!();
        // Both architectures still execute BUG() when CONFIG_BUG is disabled.
        #[cfg(all(not(nv_rs_vma_legacy_bug_table), target_arch = "x86_64"))]
        core::arch::asm!("ud2", options(noreturn));
        #[cfg(all(not(nv_rs_vma_legacy_bug_table), target_arch = "aarch64"))]
        core::arch::asm!("brk {imm}", imm = const b::NV_RS_BUG_BRK_IMM, options(noreturn));
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_vma_start_write(_vma: *mut vm_area_struct) {
    #[cfg(CONFIG_PER_VMA_LOCK)]
    let _vma = _vma.cast::<c_void>();
    #[cfg(CONFIG_PER_VMA_LOCK)]
    unsafe {
        // The caller holds the mmap write lock, so these sequence counters
        // can be read without racing another writer.
        let mm = _vma
            .byte_add(b::NV_RS_VMA_MM_OFFSET as usize)
            .cast::<*const u8>()
            .read();
        #[cfg(nv_rs_vma_write_assert)]
        assert_mmap_write_locked(mm);
        #[cfg(nv_rs_vma_legacy_debug)]
        assert_mmap_locked(mm);
        let vma_seq = _vma
            .byte_add(b::NV_RS_VMA_LOCK_SEQ_OFFSET as usize)
            .cast::<u32>();
        let mm_seq = mm
            .add(b::NV_RS_MM_LOCK_SEQ_OFFSET as usize)
            .cast::<u32>()
            .read();
        if vma_seq.read() == mm_seq {
            return;
        }

        #[cfg(nv_rs_vma_state)]
        {
            unsafe extern "C" {
                fn __vma_start_write(vma: *mut c_void, state: i32) -> i32;
            }
            __vma_start_write(_vma, b::NV_RS_TASK_UNINTERRUPTIBLE as i32);
        }
        #[cfg(nv_rs_vma_seq_state)]
        {
            unsafe extern "C" {
                fn __vma_start_write(vma: *mut c_void, seq: u32, state: i32) -> i32;
            }
            __vma_start_write(_vma, mm_seq, b::NV_RS_TASK_UNINTERRUPTIBLE as i32);
        }
        #[cfg(nv_rs_vma_seq)]
        {
            unsafe extern "C" {
                fn __vma_start_write(vma: *mut c_void, seq: u32);
            }
            __vma_start_write(_vma, mm_seq);
        }
        #[cfg(nv_rs_vma_rwsem)]
        {
            unsafe extern "C" {
                fn down_write(sem: *mut c_void);
                fn up_write(sem: *mut c_void);
            }
            let lock = _vma
                .byte_add(b::NV_RS_VMA_LOCK_OFFSET as usize)
                .cast::<*mut u8>()
                .read();
            let sem = lock.add(b::NV_RS_VMA_RWSEM_OFFSET as usize).cast();
            down_write(sem);
            vma_seq.write_volatile(mm_seq);
            up_write(sem);
        }
    }
}

export_uvm_symbol!(nv_vma_start_write);
