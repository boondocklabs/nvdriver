// SPDX-License-Identifier: MIT

//! Shared layout for the RM resolver and Linux VRAM dma-buf exporter.

use kernel::bindings as b;

pub(crate) const MAX_OBJECTS: usize = 65536;
pub(crate) const MAX_EXTENTS: usize = 1 << 20;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Extent {
    pub physical: u64,
    pub size: u64,
}

#[cfg(nv_rs_unified)]
pub(crate) type Pin = crate::rmapi_node::DmabufPin;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Pin {
    pub gpu: u32,
    pub scatter_id: u32,
    pub offset: u64,
    pub bytes: u64,
    pub dyn_bar1_cookie: u64,
}

/// Raw exports are always bus addresses. A deferred batch can contain both
/// static and dynamic VRAM offsets, but never already translated addresses.
pub(crate) fn deferred(pin: &Pin) -> bool {
    #[cfg(nv_rs_unified)]
    return pin.placement != crate::rmapi_node::ExportPlacement::BusAddress;
    #[cfg(not(nv_rs_unified))]
    { let _ = pin; false }
}

pub(crate) fn needs_dynamic(pin: &Pin) -> bool {
    #[cfg(nv_rs_unified)]
    if pin.placement == crate::rmapi_node::ExportPlacement::DynamicOffset {
        return true;
    }
    pin.dyn_bar1_cookie != 0
}

#[repr(C)]
pub(crate) struct Batch {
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
pub(crate) struct Removal {
    pub(crate) device: *mut b::pci_dev,
    pub(crate) next: *mut Removal,
}

// The kernel KVVec implementation emits out-of-line Rust overflow handlers
// with Acer's module toolchain. This bounded table uses checked allocation
// arithmetic and Kbuild's accounted kernel memory allocator.
pub(crate) struct Table<T: Copy> {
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
    pub(crate) const fn new() -> Self {
        Self {
            data: core::ptr::NonNull::dangling(),
            len: 0,
            capacity: 0,
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }
    pub(crate) fn as_ptr(&self) -> *const T {
        self.data.as_ptr()
    }
    pub(crate) fn as_mut_ptr(&mut self) -> *mut T {
        self.data.as_ptr()
    }
    pub(crate) fn as_slice(&self) -> &[T] {
        unsafe { core::slice::from_raw_parts(self.as_ptr(), self.len) }
    }
    pub(crate) fn iter(&self) -> core::slice::Iter<'_, T> {
        self.as_slice().iter()
    }

    pub(crate) fn reserve(&mut self, additional: usize) -> Result<(), ()> {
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
            #[cfg(nv_rs_unified)]
            crate::mem_ops_native::copy_bytes(
                data.as_ptr().cast(),
                self.as_ptr().cast(),
                self.len * core::mem::size_of::<T>(),
            );
            #[cfg(not(nv_rs_unified))]
            core::ptr::copy_nonoverlapping(self.as_ptr(), data.as_ptr(), self.len);
            if self.capacity != 0 {
                b::kvfree(self.as_ptr().cast());
            }
        }
        self.data = data;
        self.capacity = capacity;
        Ok(())
    }

    pub(crate) fn extend_from_slice(&mut self, items: &[T]) -> Result<(), ()> {
        self.reserve(items.len())?;
        unsafe {
            #[cfg(nv_rs_unified)]
            crate::mem_ops_native::copy_bytes(
                self.as_mut_ptr().add(self.len).cast(),
                items.as_ptr().cast(),
                items.len() * core::mem::size_of::<T>(),
            );
            #[cfg(not(nv_rs_unified))]
            core::ptr::copy_nonoverlapping(
                items.as_ptr(),
                self.as_mut_ptr().add(self.len),
                items.len(),
            );
        };
        self.len = self.len.wrapping_add(items.len());
        Ok(())
    }

    pub(crate) fn push_within_capacity(&mut self, value: T) -> Result<(), ()> {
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
