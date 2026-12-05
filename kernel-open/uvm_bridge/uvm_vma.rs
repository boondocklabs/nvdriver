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
