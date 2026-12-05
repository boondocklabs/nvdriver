// SPDX-License-Identifier: MIT
//! Kernel allocation and locking interfaces used by freestanding UVM builds.

use core::{
    cell::UnsafeCell,
    ffi::{c_void, CStr},
    marker::PhantomData,
    mem::MaybeUninit,
    ops::{Deref, DerefMut},
    ptr::{self, NonNull},
};

#[allow(
    dead_code,
    improper_ctypes,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]
mod bindings {
    include!(env!("NV_RS_UVM_PLATFORM_BINDINGS"));
}

pub(super) const PAGE_SHIFT: usize = bindings::NV_RS_PAGE_SHIFT as usize;

pub(super) fn allocate(size: usize, zeroed: bool) -> Option<NonNull<u8>> {
    let flags = (bindings::NV_RS_GFP_KERNEL | if zeroed { bindings::NV_RS_GFP_ZERO } else { 0 })
        as bindings::gfp_t;
    let node = bindings::NV_RS_NUMA_NO_NODE as i32;
    let buffer = unsafe {
        #[cfg(nv_rs_kvmalloc_internal)]
        {
            bindings::__kvmalloc_node_noprof(
                size,
                #[cfg(CONFIG_SLAB_BUCKETS)]
                ptr::null_mut(),
                #[cfg(nv_rs_kvmalloc_aligned)]
                1,
                flags,
                node,
            )
        }
        #[cfg(all(not(nv_rs_kvmalloc_internal), nv_rs_kvmalloc_noprof))]
        {
            bindings::kvmalloc_node_noprof(size, flags, node)
        }
        #[cfg(not(any(nv_rs_kvmalloc_internal, nv_rs_kvmalloc_noprof)))]
        {
            bindings::kvmalloc_node(size, flags, node)
        }
    };
    NonNull::new(buffer.cast())
}

pub(super) unsafe fn free(buffer: NonNull<u8>) {
    unsafe { bindings::kvfree(buffer.as_ptr().cast()) };
}

pub(super) fn allocate_exact(size: usize) -> Option<NonNull<c_void>> {
    let flags = (bindings::NV_RS_GFP_KERNEL | bindings::NV_RS_GFP_ZERO) as bindings::gfp_t;
    #[cfg(nv_rs_alloc_pages_noprof)]
    let page = unsafe { bindings::alloc_pages_exact_noprof(size, flags) };
    #[cfg(not(nv_rs_alloc_pages_noprof))]
    let page = unsafe { bindings::alloc_pages_exact(size, flags) };
    NonNull::new(page)
}

pub(super) unsafe fn free_exact(page: NonNull<c_void>, size: usize) {
    unsafe { bindings::free_pages_exact(page.as_ptr(), size) };
}

pub(super) unsafe fn page_phys(page: *const u8) -> u64 {
    if unsafe { bindings::is_vmalloc_addr(page.cast()) } {
        (unsafe { bindings::vmalloc_to_pfn(page.cast()) } as u64) << PAGE_SHIFT
    } else {
        direct_phys(page.addr())
    }
}

#[cfg(all(target_arch = "x86_64", CONFIG_DEBUG_VIRTUAL))]
pub(super) fn direct_phys(address: usize) -> u64 {
    unsafe extern "C" {
        fn __phys_addr(address: usize) -> u64;
    }
    unsafe { __phys_addr(address) }
}

#[cfg(all(target_arch = "x86_64", not(CONFIG_DEBUG_VIRTUAL)))]
pub(super) fn direct_phys(address: usize) -> u64 {
    unsafe extern "C" {
        static page_offset_base: usize;
    }
    let base = if bindings::NV_RS_X86_STATIC_PAGE_OFFSET != 0 {
        bindings::NV_RS_X86_PAGE_OFFSET as usize
    } else {
        unsafe { ptr::read_volatile(&raw const page_offset_base) }
    };
    address.wrapping_sub(base) as u64
}

#[cfg(all(target_arch = "aarch64", CONFIG_DEBUG_VIRTUAL))]
pub(super) fn direct_phys(address: usize) -> u64 {
    unsafe extern "C" {
        fn __virt_to_phys(address: usize) -> u64;
    }
    unsafe { __virt_to_phys(address) }
}

#[cfg(all(target_arch = "aarch64", not(CONFIG_DEBUG_VIRTUAL)))]
pub(super) fn direct_phys(address: usize) -> u64 {
    unsafe extern "C" {
        static memstart_addr: i64;
    }
    const PAGE_OFFSET: u64 = 0u64.wrapping_sub(1 << bindings::NV_RS_ARM64_VA_BITS);
    let start = unsafe { ptr::read_volatile(&raw const memstart_addr) };
    let address = ((address as i64) << 8 >> 8) as u64;
    address.wrapping_sub(PAGE_OFFSET).wrapping_add(start as u64)
}

pub(super) struct GlobalMutex<T> {
    lock: UnsafeCell<MaybeUninit<bindings::mutex>>,
    #[cfg(any(not(nv_rs_mutex_split), CONFIG_DEBUG_LOCK_ALLOC))]
    key: UnsafeCell<MaybeUninit<bindings::lock_class_key>>,
    value: UnsafeCell<T>,
}

// SAFETY: the kernel mutex serializes access to the value.
unsafe impl<T: Send> Sync for GlobalMutex<T> {}

impl<T> GlobalMutex<T> {
    pub(super) const fn new(value: T) -> Self {
        Self {
            lock: UnsafeCell::new(MaybeUninit::uninit()),
            #[cfg(any(not(nv_rs_mutex_split), CONFIG_DEBUG_LOCK_ALLOC))]
            key: UnsafeCell::new(MaybeUninit::zeroed()),
            value: UnsafeCell::new(value),
        }
    }

    fn raw(&self) -> *mut bindings::mutex {
        self.lock.get().cast()
    }

    /// Initialize one static mutex before it can be acquired.
    pub(super) unsafe fn init(&'static self, name: &'static CStr) {
        #[cfg(not(nv_rs_mutex_split))]
        unsafe {
            bindings::__mutex_init(self.raw(), name.as_ptr(), self.key.get().cast());
        }
        #[cfg(all(nv_rs_mutex_split, CONFIG_DEBUG_LOCK_ALLOC))]
        unsafe {
            bindings::mutex_init_lockdep(self.raw(), name.as_ptr(), self.key.get().cast());
        }
        #[cfg(all(nv_rs_mutex_split, not(CONFIG_DEBUG_LOCK_ALLOC)))]
        unsafe {
            let _ = name;
            bindings::mutex_init_generic(self.raw());
        }
    }

    pub(super) fn lock(&'static self) -> Guard<'static, T> {
        unsafe { bindings::mutex_lock(self.raw()) };
        Guard {
            mutex: self,
            not_send: PhantomData,
        }
    }
}

pub(super) struct Guard<'a, T> {
    mutex: &'a GlobalMutex<T>,
    not_send: PhantomData<*mut ()>,
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        unsafe { &*self.mutex.value.get() }
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.mutex.value.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.mutex.raw()) };
    }
}
