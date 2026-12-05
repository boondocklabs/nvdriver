// SPDX-License-Identifier: MIT

//! Shared layout for the RM resolver and Linux VRAM dma-buf exporter.

use kernel::bindings as b;

pub(super) const MAX_OBJECTS: usize = 65536;
pub(super) const MAX_EXTENTS: usize = 1 << 20;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Extent {
    pub physical: u64,
    pub size: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Pin {
    pub gpu: u32,
    pub scatter_id: u32,
    pub offset: u64,
    pub bytes: u64,
}

#[repr(C)]
pub(super) struct Batch {
    pub(crate) device: *mut b::pci_dev,
    pub(crate) owner: u64,
    pub(crate) client: u32,
    pub(crate) gpu: u32,
    pub(crate) total_objects: u32,
    pub(crate) total_size: u64,
    pub(crate) allow_mmap: bool,
    pub(crate) extents: *const Extent,
    pub(crate) extent_count: usize,
    pub(crate) pins: *const Pin,
    pub(crate) pin_count: usize,
}

#[repr(C)]
pub(super) struct Removal {
    pub(crate) device: *mut b::pci_dev,
    pub(crate) next: *mut Removal,
}

// The kernel KVVec implementation emits out-of-line Rust overflow handlers
// with Acer's module toolchain. This bounded table uses checked allocation
// arithmetic and Kbuild's accounted kernel memory allocator.
pub(super) struct Table<T: Copy> {
    data: core::ptr::NonNull<T>,
    len: usize,
    capacity: usize,
}

impl<T: Copy> Default for Table<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> Table<T> {
    pub(super) const fn new() -> Self {
        Self {
            data: core::ptr::NonNull::dangling(),
            len: 0,
            capacity: 0,
        }
    }
    pub(super) fn len(&self) -> usize {
        self.len
    }
    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub(super) fn capacity(&self) -> usize {
        self.capacity
    }
    pub(super) fn as_ptr(&self) -> *const T {
        self.data.as_ptr()
    }
    pub(super) fn as_mut_ptr(&mut self) -> *mut T {
        self.data.as_ptr()
    }
    pub(super) fn as_slice(&self) -> &[T] {
        unsafe { core::slice::from_raw_parts(self.as_ptr(), self.len) }
    }
    pub(super) fn iter(&self) -> core::slice::Iter<'_, T> {
        self.as_slice().iter()
    }

    pub(super) fn reserve(&mut self, additional: usize) -> Result<(), ()> {
        let required = self.len.checked_add(additional).ok_or(())?;
        if required <= self.capacity {
            return Ok(());
        }
        if required > MAX_EXTENTS {
            return Err(());
        }
        let capacity = required
            .max(self.capacity.saturating_mul(2))
            .min(MAX_EXTENTS);
        let bytes = capacity.checked_mul(core::mem::size_of::<T>()).ok_or(())?;
        let data = core::ptr::NonNull::new(
            unsafe {
                b::__kvmalloc_node_noprof(
                    bytes,
                    core::ptr::null_mut(),
                    core::mem::align_of::<T>() as _,
                    b::GFP_KERNEL_ACCOUNT,
                    b::NUMA_NO_NODE,
                )
            }
            .cast::<T>(),
        )
        .ok_or(())?;
        unsafe {
            core::ptr::copy_nonoverlapping(self.as_ptr(), data.as_ptr(), self.len);
            if self.capacity != 0 {
                b::kvfree(self.as_ptr().cast());
            }
        }
        self.data = data;
        self.capacity = capacity;
        Ok(())
    }

    pub(super) fn extend_from_slice(&mut self, items: &[T]) -> Result<(), ()> {
        self.reserve(items.len())?;
        unsafe {
            core::ptr::copy_nonoverlapping(
                items.as_ptr(),
                self.as_mut_ptr().add(self.len),
                items.len(),
            )
        };
        self.len = self.len.wrapping_add(items.len());
        Ok(())
    }

    pub(super) fn push_within_capacity(&mut self, value: T) -> Result<(), ()> {
        if self.len == self.capacity {
            return Err(());
        }
        unsafe { self.as_mut_ptr().add(self.len).write(value) };
        self.len = self.len.wrapping_add(1);
        Ok(())
    }
}

impl<T: Copy> Drop for Table<T> {
    fn drop(&mut self) {
        if self.capacity != 0 {
            unsafe { b::kvfree(self.as_ptr().cast()) };
        }
    }
}
