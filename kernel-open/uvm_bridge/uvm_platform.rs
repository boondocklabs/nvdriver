// SPDX-License-Identifier: MIT
//! Kernel allocation and locking interfaces used by freestanding UVM builds.

use super::uvm_memory::BufferKind;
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
    non_upper_case_globals,
    unnecessary_transmutes,
    unsafe_op_in_unsafe_fn
)]
pub(super) mod bindings {
    include!(env!("NV_RS_UVM_PLATFORM_BINDINGS"));
    #[cfg(nv_rs_uvm_gcc_randstruct)]
    include!(env!("NV_RS_UVM_GCC_LAYOUT"));
}

#[cfg(all(nv_rs_uvm_gpu_standalone, nv_rs_uvm_trace_mmio))]
mod uvm_mmio_trace;

#[cfg(nv_rs_uvm_alloc_profile)]
mod uvm_alloc_profile;

#[cfg(any(nv_rs_uvm_warn, nv_rs_vma_legacy_bug_table))]
mod uvm_warn;
#[cfg(nv_rs_vma_legacy_bug_table)]
pub(super) use uvm_warn::bug_trap;
#[cfg(nv_rs_uvm_warn)]
pub(super) use uvm_warn::warn_trap;
#[cfg(any(nv_rs_uvm_warn, nv_rs_vma_legacy_bug_table))]
pub(super) use uvm_warn::{concat_warn_asm, emit_trap, trap_at_caller, warn_asm};

pub(super) const PAGE_SHIFT: usize = bindings::NV_RS_PAGE_SHIFT as usize;

#[cfg_attr(nv_rs_uvm_partition_random, track_caller)]
pub(super) fn allocate(size: usize, kind: BufferKind) -> Option<NonNull<u8>> {
    let zeroed = kind.zeroed();
    let flags = (bindings::NV_RS_GFP_KERNEL | if zeroed { bindings::NV_RS_GFP_ZERO } else { 0 })
        as bindings::gfp_t;
    let node = bindings::NV_RS_NUMA_NO_NODE as i32;
    #[cfg(nv_rs_uvm_partition_random)]
    let token = bindings::kmalloc_token_t {
        // The kernel hashes a call-site address with a per-boot seed. Rust
        // provides a static location record for each caller of allocate.
        v: core::panic::Location::caller() as *const _ as usize as _,
    };
    #[cfg(nv_rs_uvm_partition_typed)]
    let token = bindings::kmalloc_token_t {
        // An untyped byte count uses Clang's default token. The DMA address
        // array uses the same token as kvmalloc_array(..., sizeof(u64), ...).
        v: match kind {
            BufferKind::ZeroedBytes => 0,
            BufferKind::PhysicalAddresses => bindings::NV_RS_UVM_PAGE_ARRAY_TOKEN as _,
        },
    };
    let allocate = || unsafe {
        #[cfg(nv_rs_kvmalloc_internal)]
        {
            bindings::__kvmalloc_node_noprof(
                size,
                #[cfg(CONFIG_SLAB_BUCKETS)]
                ptr::null_mut(),
                #[cfg(any(nv_rs_uvm_partition_random, nv_rs_uvm_partition_typed))]
                token,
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
    #[cfg(nv_rs_uvm_alloc_profile)]
    let buffer = uvm_alloc_profile::profile(uvm_alloc_profile::virtual_tag(), allocate);
    #[cfg(not(nv_rs_uvm_alloc_profile))]
    let buffer = allocate();
    NonNull::new(buffer.cast())
}

pub(super) unsafe fn free(buffer: NonNull<u8>) {
    unsafe { bindings::kvfree(buffer.as_ptr().cast()) };
}

pub(super) fn allocate_exact(size: usize) -> Option<NonNull<c_void>> {
    let flags = (bindings::NV_RS_GFP_KERNEL | bindings::NV_RS_GFP_ZERO) as bindings::gfp_t;
    let allocate = || unsafe {
        #[cfg(nv_rs_alloc_pages_noprof)]
        {
            bindings::alloc_pages_exact_noprof(size, flags)
        }
        #[cfg(not(nv_rs_alloc_pages_noprof))]
        {
            bindings::alloc_pages_exact(size, flags)
        }
    };
    #[cfg(nv_rs_uvm_alloc_profile)]
    let page = uvm_alloc_profile::profile(uvm_alloc_profile::exact_tag(), allocate);
    #[cfg(not(nv_rs_uvm_alloc_profile))]
    let page = allocate();
    NonNull::new(page)
}

pub(super) unsafe fn free_exact(page: NonNull<c_void>, size: usize) {
    unsafe { bindings::free_pages_exact(page.as_ptr(), size) };
}

pub(super) unsafe fn page_phys(page: *const u8) -> u64 {
    #[cfg(nv_rs_uvm_inline_vmalloc)]
    let vmalloc = vmalloc_range().contains(&page.addr());
    #[cfg(not(nv_rs_uvm_inline_vmalloc))]
    let vmalloc = unsafe { bindings::is_vmalloc_addr(page.cast()) };
    if vmalloc {
        (unsafe { bindings::vmalloc_to_pfn(page.cast()) } as u64) << PAGE_SHIFT
    } else {
        direct_phys(page.addr())
    }
}

#[cfg(all(nv_rs_uvm_inline_vmalloc, not(nv_rs_uvm_dynamic_vmalloc)))]
fn vmalloc_range() -> core::ops::Range<usize> {
    bindings::NV_RS_VMALLOC_START as usize..bindings::NV_RS_VMALLOC_END as usize
}

#[cfg(nv_rs_uvm_dynamic_vmalloc)]
fn vmalloc_range() -> core::ops::Range<usize> {
    unsafe extern "C" {
        static vmalloc_base: usize;
        #[cfg(nv_rs_uvm_vmalloc_runtime_depth)]
        static pgdir_shift: u32;
    }

    let start = unsafe { vmalloc_base };
    let size = bindings::NV_RS_VMALLOC_SIZE as usize;
    // Linux 4.19 sets pgdir_shift to 48 when it enables five-level paging.
    #[cfg(nv_rs_uvm_vmalloc_runtime_depth)]
    let size = if unsafe { pgdir_shift } == 48 {
        bindings::NV_RS_VMALLOC_SIZE_L5 as usize
    } else {
        size
    };
    start..start + size - 1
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
    #[cfg(nv_rs_mutex_rt_legacy)]
    rt_key: UnsafeCell<MaybeUninit<bindings::lock_class_key>>,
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
            #[cfg(nv_rs_mutex_rt_legacy)]
            rt_key: UnsafeCell::new(MaybeUninit::zeroed()),
            value: UnsafeCell::new(value),
        }
    }

    fn raw(&self) -> *mut bindings::mutex {
        self.lock.get().cast()
    }

    /// Initialize one static mutex before it can be acquired.
    pub(super) unsafe fn init(&'static self, name: &'static CStr) {
        #[cfg(all(not(nv_rs_mutex_split), not(CONFIG_PREEMPT_RT)))]
        unsafe {
            bindings::__mutex_init(self.raw(), name.as_ptr(), self.key.get().cast());
        }
        #[cfg(nv_rs_mutex_rt_legacy)]
        unsafe {
            // Linux initializes the inner RT lock and the outer mutex
            // with separate lockdep classes.
            bindings::__rt_mutex_init(
                &raw mut (*self.raw()).lock,
                name.as_ptr(),
                self.rt_key.get().cast(),
            );
            bindings::__mutex_do_init(self.raw(), name.as_ptr(), self.key.get().cast());
        }
        #[cfg(all(not(nv_rs_mutex_split), CONFIG_PREEMPT_RT, not(nv_rs_mutex_rt_legacy)))]
        unsafe {
            bindings::rt_mutex_base_init(&raw mut (*self.raw()).rtmutex);
            bindings::__mutex_rt_init(self.raw(), name.as_ptr(), self.key.get().cast());
        }
        #[cfg(all(nv_rs_mutex_split, CONFIG_DEBUG_LOCK_ALLOC))]
        unsafe {
            #[cfg(not(CONFIG_PREEMPT_RT))]
            use bindings::mutex_init_lockdep as init;
            #[cfg(CONFIG_PREEMPT_RT)]
            use bindings::mutex_rt_init_lockdep as init;
            init(self.raw(), name.as_ptr(), self.key.get().cast());
        }
        #[cfg(all(nv_rs_mutex_split, not(CONFIG_DEBUG_LOCK_ALLOC)))]
        unsafe {
            #[cfg(not(CONFIG_PREEMPT_RT))]
            use bindings::mutex_init_generic as init;
            #[cfg(CONFIG_PREEMPT_RT)]
            use bindings::mutex_rt_init_generic as init;
            let _ = name;
            init(self.raw());
        }
    }

    pub(super) fn lock(&'static self) -> Guard<'static, T> {
        #[cfg(CONFIG_DEBUG_LOCK_ALLOC)]
        unsafe {
            #[cfg(nv_rs_mutex_rt_legacy)]
            use bindings::_mutex_lock_nested as lock;
            #[cfg(not(nv_rs_mutex_rt_legacy))]
            use bindings::mutex_lock_nested as lock;
            lock(self.raw(), 0);
        }
        #[cfg(not(CONFIG_DEBUG_LOCK_ALLOC))]
        unsafe {
            #[cfg(nv_rs_mutex_rt_legacy)]
            use bindings::_mutex_lock as lock;
            #[cfg(not(nv_rs_mutex_rt_legacy))]
            use bindings::mutex_lock as lock;
            lock(self.raw());
        }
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
        #[cfg(nv_rs_mutex_rt_legacy)]
        use bindings::_mutex_unlock as unlock;
        #[cfg(not(nv_rs_mutex_rt_legacy))]
        use bindings::mutex_unlock as unlock;
        unsafe { unlock(self.mutex.raw()) };
    }
}

#[cfg(nv_rs_uvm_gpu_standalone)]
static mut POLL_WORK: MaybeUninit<bindings::delayed_work> = MaybeUninit::zeroed();
#[cfg(nv_rs_uvm_gpu_standalone)]
static mut TIMER_KEY: MaybeUninit<bindings::lock_class_key> = MaybeUninit::zeroed();
#[cfg(all(nv_rs_uvm_gpu_standalone, CONFIG_LOCKDEP))]
static mut WORK_KEY: MaybeUninit<bindings::lock_class_key> = MaybeUninit::zeroed();

#[cfg(nv_rs_uvm_gpu_standalone)]
pub(super) fn poll_work() -> *mut bindings::delayed_work {
    (&raw mut POLL_WORK).cast()
}

// On cross-DSO CFI kernels the exported timer symbol names the function
// body, while indirect callers must go through a checked entry address.
#[cfg(nv_rs_uvm_legacy_cfi)]
pub(super) unsafe extern "C" fn legacy_poll_timer(timer: *mut bindings::timer_list) {
    unsafe { bindings::delayed_work_timer_fn(timer) };
}

#[cfg(nv_rs_uvm_gpu_standalone)]
pub(super) unsafe fn init_poll_work(callback: unsafe extern "C" fn(*mut bindings::work_struct)) {
    let delayed = poll_work();
    // Match INIT_DELAYED_WORK for a static item initialized before publication.
    unsafe {
        let work = &raw mut (*delayed).work;
        #[cfg(CONFIG_DEBUG_OBJECTS_WORK)]
        bindings::__init_work(work, 0);
        (*work).data.counter = bindings::NV_RS_WORK_NO_POOL as _;
        let entry = &raw mut (*work).entry;
        (*entry).next = entry;
        (*entry).prev = entry;
        (*work).func = Some(callback);
        #[cfg(all(CONFIG_LOCKDEP, nv_rs_work_lockdep_legacy))]
        bindings::lockdep_init_map(
            &raw mut (*work).lockdep_map,
            c"(work_completion)uvm_poll".as_ptr(),
            (&raw mut WORK_KEY).cast(),
            0,
        );
        #[cfg(all(CONFIG_LOCKDEP, not(nv_rs_work_lockdep_legacy)))]
        bindings::lockdep_init_map_type(
            &raw mut (*work).lockdep_map,
            c"(work_completion)uvm_poll".as_ptr(),
            (&raw mut WORK_KEY).cast(),
            0,
            bindings::NV_RS_LOCK_WAIT_INV as _,
            bindings::NV_RS_LOCK_WAIT_INV as _,
            bindings::NV_RS_LOCK_NORMAL as _,
        );

        #[cfg(nv_rs_timer_init_key)]
        let init_timer = bindings::timer_init_key;
        #[cfg(not(nv_rs_timer_init_key))]
        let init_timer = bindings::init_timer_key;
        #[cfg(nv_rs_uvm_legacy_cfi)]
        let timer_callback = legacy_poll_timer;
        #[cfg(not(nv_rs_uvm_legacy_cfi))]
        let timer_callback = bindings::delayed_work_timer_fn;
        let timer = &raw mut (*delayed).timer;
        #[cfg(nv_rs_timer_legacy)]
        {
            init_timer(
                timer,
                bindings::NV_RS_TIMER_IRQSAFE,
                c"uvm_poll_timer".as_ptr(),
                (&raw mut TIMER_KEY).cast(),
            );
            (*timer).function = Some(timer_callback);
            (*timer).data = delayed.addr() as _;
        }
        #[cfg(not(nv_rs_timer_legacy))]
        init_timer(
            timer,
            Some(timer_callback),
            bindings::NV_RS_TIMER_IRQSAFE,
            c"uvm_poll_timer".as_ptr(),
            (&raw mut TIMER_KEY).cast(),
        );
    }
}

#[cfg(nv_rs_uvm_gpu_standalone)]
pub(super) fn schedule_poll_work() {
    unsafe {
        #[cfg(nv_rs_system_percpu_wq)]
        let queue = bindings::system_percpu_wq;
        #[cfg(not(nv_rs_system_percpu_wq))]
        let queue = bindings::system_wq;
        bindings::queue_delayed_work_on(
            bindings::NV_RS_WORK_CPU_UNBOUND as i32,
            queue,
            poll_work(),
            1,
        );
    }
}

#[cfg(nv_rs_uvm_gpu_standalone)]
pub(super) unsafe fn set_pci_dma_mask(pci: *mut c_void, limit: u64) {
    unsafe {
        let device = pci.byte_add(bindings::NV_RS_PCI_DEVICE_OFFSET as usize);
        #[cfg(nv_rs_uvm_inline_dma)]
        {
            use self::bindings::{NV_RS_COHERENT_DMA_MASK_OFFSET, NV_RS_DMA_MASK_OFFSET};

            let mask = device
                .byte_add(NV_RS_DMA_MASK_OFFSET as usize)
                .cast::<*mut u64>()
                .read();
            if !mask.is_null() && legacy_dma_supported(device, limit) {
                #[cfg(nv_rs_uvm_legacy_sme_warn)]
                legacy_dma_check_sme(device, limit);
                mask.write(limit);
                if legacy_dma_supported(device, limit) {
                    #[cfg(nv_rs_uvm_legacy_sme_warn)]
                    legacy_dma_check_sme(device, limit);
                    device
                        .byte_add(NV_RS_COHERENT_DMA_MASK_OFFSET as usize)
                        .cast::<u64>()
                        .write(limit);
                }
            }
        }
        #[cfg(not(nv_rs_uvm_inline_dma))]
        if bindings::dma_set_mask(device, limit) == 0 {
            bindings::dma_set_coherent_mask(device, limit);
        }
    }
}

#[cfg(all(nv_rs_uvm_gpu_standalone, nv_rs_uvm_inline_dma))]
unsafe fn legacy_dma_supported(device: *mut c_void, limit: u64) -> bool {
    type DmaSupported = unsafe extern "C" fn(*mut c_void, u64) -> core::ffi::c_int;
    unsafe extern "C" {
        #[cfg(target_arch = "aarch64")]
        static dummy_dma_ops: [u8; bindings::NV_RS_DMA_OPS_SIZE as usize];
        #[cfg(target_arch = "x86_64")]
        static dma_ops: *const u8;
    }

    unsafe {
        let ops = device
            .byte_add(bindings::NV_RS_DMA_OPS_OFFSET as usize)
            .cast::<*const u8>()
            .read();
        let ops = if ops.is_null() {
            #[cfg(target_arch = "aarch64")]
            let default = (&raw const dummy_dma_ops).cast();
            #[cfg(target_arch = "x86_64")]
            let default = dma_ops;
            default
        } else {
            ops
        };
        if ops.is_null() {
            return false;
        }
        let supported = ops
            .add(bindings::NV_RS_DMA_SUPPORTED_OFFSET as usize)
            .cast::<Option<DmaSupported>>()
            .read();
        supported.is_none_or(|supported| supported(device, limit) != 0)
    }
}

#[cfg(all(nv_rs_uvm_gpu_standalone, nv_rs_uvm_legacy_sme_warn))]
unsafe fn legacy_dma_check_sme(device: *mut c_void, limit: u64) {
    unsafe extern "C" {
        static sme_me_mask: u64;
        #[cfg(not(nv_rs_uvm_legacy_sme_inline))]
        fn sme_active() -> bool;
        #[cfg_attr(nv_rs_uvm_legacy_dev_warn, link_name = "dev_warn")]
        #[cfg_attr(not(nv_rs_uvm_legacy_dev_warn), link_name = "_dev_warn")]
        fn warn_device(device: *mut c_void, format: *const core::ffi::c_char, ...);
    }

    let mask = unsafe { sme_me_mask };
    #[cfg(nv_rs_uvm_legacy_sme_inline)]
    let active = mask != 0;
    #[cfg(not(nv_rs_uvm_legacy_sme_inline))]
    let active = unsafe { sme_active() };
    if active && limit < ((mask << 1) - 1) {
        unsafe {
            warn_device(
                device,
                c"SME is active, device will require DMA bounce buffers\n".as_ptr(),
            );
        }
    }
}

#[cfg(all(nv_rs_uvm_gpu_standalone, CONFIG_GENERIC_IOMAP))]
pub(super) unsafe fn read_mmio(address: *const c_void) -> u32 {
    unsafe { bindings::ioread32(address.cast_mut()) }
}

#[cfg(all(nv_rs_uvm_gpu_standalone, CONFIG_GENERIC_IOMAP))]
pub(super) unsafe fn write_mmio(address: *mut c_void, value: u32) {
    unsafe { bindings::iowrite32(value, address) };
}

#[cfg(all(
    nv_rs_uvm_gpu_standalone,
    target_arch = "aarch64",
    not(CONFIG_GENERIC_IOMAP)
))]
#[cfg_attr(nv_rs_uvm_trace_mmio, inline(never))]
pub(super) unsafe fn read_mmio(address: *const c_void) -> u32 {
    #[cfg(nv_rs_uvm_trace_mmio)]
    let trace = uvm_mmio_trace::TraceSite::capture();
    #[cfg(nv_rs_uvm_trace_mmio)]
    unsafe {
        trace.before_read(address);
    };
    let value: u32;
    // Match readl(): the alternative records let Linux patch the device-load
    // errata, followed by dma_rmb() and a control dependency on the read.
    unsafe {
        core::arch::asm!(
            ".if {has_olympus}",
            "3: nop",
            ".pushsection .altinstructions, \"a\"",
            ".word 3b - ., 4f - .",
            ".hword {olympus}",
            ".byte 4, 4",
            ".popsection",
            ".subsection 1",
            "4: dmb osh",
            ".previous",
            ".endif",
            "5: ldr {value:w}, [{address}]",
            ".pushsection .altinstructions, \"a\"",
            ".word 5b - ., 6f - .",
            ".hword {acquire}",
            ".byte 4, 4",
            ".popsection",
            ".subsection 1",
            "6: ldar {value:w}, [{address}]",
            ".previous",
            "dmb oshld",
            "eor {dependency:w}, {value:w}, {value:w}",
            "cbnz {dependency:w}, .",
            has_olympus = const bindings::NV_RS_ARM64_HAS_OLYMPUS_1027,
            olympus = const bindings::NV_RS_ARM64_OLYMPUS_1027,
            acquire = const bindings::NV_RS_ARM64_DEVICE_LOAD_ACQUIRE,
            address = in(reg) address,
            value = lateout(reg) value,
            dependency = out(reg) _,
            options(nostack, preserves_flags),
        );
    }
    // Device registers are little-endian. The trace records the CPU value.
    let value = u32::from_le(value);
    #[cfg(nv_rs_uvm_trace_mmio)]
    unsafe {
        trace.after_read(address, value);
    };
    value
}

#[cfg(all(
    nv_rs_uvm_gpu_standalone,
    target_arch = "aarch64",
    not(CONFIG_GENERIC_IOMAP)
))]
#[cfg_attr(nv_rs_uvm_trace_mmio, inline(never))]
pub(super) unsafe fn write_mmio(address: *mut c_void, value: u32) {
    #[cfg(nv_rs_uvm_trace_mmio)]
    let trace = uvm_mmio_trace::TraceSite::capture();
    #[cfg(nv_rs_uvm_trace_mmio)]
    unsafe {
        trace.before_write(address, value);
    };
    // Match writel()'s dma_wmb() before the device write.
    unsafe {
        core::arch::asm!(
            "dmb oshst",
            "str {value:w}, [{address}]",
            address = in(reg) address,
            value = in(reg) value.to_le(),
            options(nostack, preserves_flags),
        );
    }
    #[cfg(nv_rs_uvm_trace_mmio)]
    unsafe {
        trace.after_write(address, value);
    };
}
