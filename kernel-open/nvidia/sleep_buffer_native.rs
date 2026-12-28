// SPDX-License-Identifier: MIT
//! Bidirectional system memory for the CE suspend image. Ownership stays with
//! the GPU after a failed wait, until GSP shutdown or a verified PCI reset.

use crate::{
    kernel_vec::AutoKernelVec,
    pci_adapter_native as pci,
    retained_native::{self, Link, Owner},
    uvm_page_native::page_layout::direct_address,
};
#[cfg(nv_rs_unified)]
use core::pin::Pin;
use core::{
    ffi::c_void,
    ptr::{self, NonNull},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b,
};

const MAX_ORDER: u32 = 21 - b::PAGE_SHIFT;
const DIRECTION: b::dma_data_direction = b::dma_data_direction::DMA_BIDIRECTIONAL;
const NO_MEMORY: i32 = -(b::ENOMEM as i32);
const INVALID: i32 = -(b::EINVAL as i32);
const GONE: i32 = -(b::ENODEV as i32);

fn reschedule() {
    #[cfg(any(not(CONFIG_PREEMPTION), CONFIG_PREEMPT_DYNAMIC))]
    // SAFETY: allocation, restore and release run in sleepable process context.
    unsafe {
        b::__cond_resched();
    }
}

struct Chunk {
    page: NonNull<b::page>,
    dma: b::dma_addr_t,
    start: u64,
    order: u32,
}

impl Chunk {
    fn size(&self) -> usize {
        b::PAGE_SIZE << self.order
    }

    fn allocate(dev: NonNull<b::device>, start: u64, order: u32) -> Option<Self> {
        // Avoid invoking the OOM killer for an optional save.
        // Sparse saves leave unused space in the hibernation image.
        let flags = b::GFP_KERNEL
            | b::__GFP_ZERO
            | b::__GFP_NOWARN
            | if order == 0 {
                1 << b::___GFP_RETRY_MAYFAIL_BIT
            } else {
                (1 << b::___GFP_NORETRY_BIT) | (1 << b::___GFP_COMP_BIT)
            };
        // SAFETY: the caller holds the device and owns each compound allocation
        // until the corresponding unmap and free in Backing::drop.
        unsafe {
            let page = NonNull::new(b::alloc_pages_noprof(flags, order))?;
            let dma = b::dma_map_page_attrs(
                dev.as_ptr(),
                page.as_ptr(),
                0,
                b::PAGE_SIZE << order,
                DIRECTION,
                0,
            );
            #[cfg(CONFIG_DMA_API_DEBUG)]
            b::debug_dma_mapping_error(dev.as_ptr(), dma);
            if dma == b::dma_addr_t::MAX {
                b::__free_pages(page.as_ptr(), order);
                return None;
            }
            Some(Self {
                page,
                dma,
                start,
                order,
            })
        }
    }
}

/// The retained and abandoned list links are embedded so an error path
/// never needs memory to preserve a live DMA mapping.
pub(crate) struct Backing {
    retained: Link,
    next: *mut Self,
    gpu_id: u32,
    pci: Option<NonNull<c_void>>,
    dev: NonNull<b::device>,
    chunks: AutoKernelVec<Chunk>,
}

impl Drop for Backing {
    fn drop(&mut self) {
        for c in self.chunks.0.iter() {
            // SAFETY: no active CE references remain. The PCI lease or retained
            // list keeps this device alive through the last unmap.
            unsafe {
                b::dma_unmap_page_attrs(self.dev.as_ptr(), c.dma, c.size(), DIRECTION, 0);
                b::__free_pages(c.page.as_ptr(), c.order);
            }
            reschedule();
        }
        if let Some(pci) = self.pci.take() {
            // SAFETY: this reference was acquired by new and has not been transferred.
            unsafe { pci::nv_rs_pci_put(pci.as_ptr()) };
        }
    }
}

pub(crate) struct SleepBuffer {
    backing: KBox<Backing>,
    pub(crate) bytes: u64,
}

impl SleepBuffer {
    /// # Safety
    /// The caller holds a live PCI lease until the buffer acquires its own reference.
    pub(crate) unsafe fn new(pci: *mut c_void, bytes: u64) -> Result<Self, i32> {
        let total = usize::try_from(bytes)
            .ok()
            .and_then(|n| n.checked_next_multiple_of(b::PAGE_SIZE))
            .filter(|&n| n != 0)
            .ok_or(INVALID)?;
        let pci = NonNull::new(pci).ok_or(INVALID)?;
        // SAFETY: the caller's reference is live until we acquire our own.
        let dev = unsafe {
            if !pci::nv_rs_pci_get(pci.as_ptr()) {
                return Err(GONE);
            }
            match NonNull::new(pci::nv_rs_pci_device(pci.as_ptr()).cast()) {
                Some(dev) if !pci::nv_rs_pci_is_removed(pci.as_ptr()) => dev,
                _ => {
                    pci::nv_rs_pci_put(pci.as_ptr());
                    return Err(GONE);
                }
            }
        };
        let mut backing = KBox::new(
            Backing {
                retained: Link::new(),
                next: ptr::null_mut(),
                gpu_id: 0,
                pci: Some(pci),
                dev,
                chunks: AutoKernelVec::new(),
            },
            GFP_KERNEL,
        )
        .map_err(|_| NO_MEMORY)?;
        if !backing.chunks.0.reserve(total / b::PAGE_SIZE) {
            return Err(NO_MEMORY);
        }
        let mut order = MAX_ORDER;
        let mut done = 0;
        while done < total {
            while (b::PAGE_SIZE << order) > total - done {
                order -= 1;
            }
            let Some(chunk) = Chunk::allocate(dev, done as u64, order) else {
                // A DMA bounce buffer can be smaller than a 2 MiB allocation.
                order = order.checked_sub(1).ok_or(NO_MEMORY)?;
                continue;
            };
            done += chunk.size();
            // The worst case, all single pages, was reserved up front.
            backing.chunks.0.push(chunk).unwrap();
            reschedule();
        }
        Ok(Self { backing, bytes })
    }

    pub(crate) fn chunk(&self, index: usize) -> Option<(u64, u64)> {
        self.backing
            .chunks
            .0
            .as_slice()
            .get(index)
            .map(|c| (c.dma, c.size() as u64))
    }

    /// The CPU owns the buffer after a successful CE copy and sync.
    pub(crate) fn page(&mut self, offset: u64) -> Result<&mut [u32], i32> {
        if offset % 4096 != 0 || offset.checked_add(4096).is_none_or(|end| end > self.bytes) {
            return Err(INVALID);
        }
        reschedule();
        let chunks = self.backing.chunks.0.as_slice();
        let i = chunks.partition_point(|c| c.start <= offset);
        let c = chunks
            .get(i.checked_sub(1).ok_or(INVALID)?)
            .ok_or(INVALID)?;
        let within = (offset - c.start) as usize;
        if within + 4096 > c.size() {
            return Err(INVALID);
        }
        // SAFETY: 4 KiB aligned in one direct-mapped compound allocation,
        // exclusively borrowed until this mutable slice is released.
        Ok(unsafe {
            core::slice::from_raw_parts_mut(
                direct_address(c.page.as_ptr()).byte_add(within).cast(),
                1024,
            )
        })
    }

    pub(crate) fn sync(&self, for_cpu: bool) {
        for c in self.backing.chunks.0.iter() {
            // SAFETY: the GPU is idle for this buffer and each mapping is live.
            unsafe {
                let dev = self.backing.dev.as_ptr();
                if for_cpu {
                    b::__dma_sync_single_for_cpu(dev, c.dma, c.size(), DIRECTION);
                } else {
                    b::__dma_sync_single_for_device(dev, c.dma, c.size(), DIRECTION);
                }
            }
        }
    }

    fn pattern(seed: u64, word: u64) -> u64 {
        seed.wrapping_add(word).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }

    pub(crate) fn fill(&mut self, seed: u64) {
        self.sync(true);
        for c in self.backing.chunks.0.iter() {
            let at = direct_address(c.page.as_ptr()).cast::<u64>();
            for i in 0..c.size() / 8 {
                // SAFETY: exclusive CPU access to this aligned, mapped word.
                unsafe { at.add(i).write(Self::pattern(seed, c.start / 8 + i as u64)) };
            }
            reschedule();
        }
    }

    pub(crate) fn mismatches(&self, seed: u64) -> u64 {
        let mut wrong = 0;
        for c in self.backing.chunks.0.iter() {
            let at = direct_address(c.page.as_ptr()).cast::<u64>();
            for i in 0..c.size() / 8 {
                // SAFETY: the self-test initialized every word before the copy.
                let value = unsafe { at.add(i).read() };
                wrong += u64::from(value != Self::pattern(seed, c.start / 8 + i as u64));
            }
            reschedule();
        }
        wrong
    }

    pub(crate) fn abandon(self, gpu_id: u32) {
        let raw = KBox::into_raw(self.backing);
        // SAFETY: ownership transfers to the list under its own lock.
        with_abandoned(|list| unsafe {
            (*raw).gpu_id = gpu_id;
            (*raw).next = list.head;
            list.head = raw;
        });
    }
}

struct Abandoned {
    head: *mut Backing,
}
// SAFETY: the list owns all linked buffers. Only the lock holder can detach them.
unsafe impl Send for Abandoned {}

#[cfg(nv_rs_unified)]
kernel::sync::global_lock! {
    unsafe(uninit) static ABANDONED: SpinLock<Abandoned> = Abandoned { head: ptr::null_mut() };
}

/// # Safety
/// Called once at module initialization before registering PCI devices.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn init() {
    // SAFETY: this module has exclusive initialization access.
    unsafe { ABANDONED.init() };
}

fn with_abandoned<T>(f: impl FnOnce(&mut Abandoned) -> T) -> T {
    #[cfg(nv_rs_unified)]
    return f(&mut ABANDONED.lock());
    #[cfg(not(nv_rs_unified))]
    {
        static ABANDONED: std::sync::Mutex<Abandoned> = std::sync::Mutex::new(Abandoned {
            head: ptr::null_mut(),
        });
        f(&mut ABANDONED.lock().unwrap())
    }
}

fn drain(gpu_id: u32, retain: bool) {
    let mut batch = with_abandoned(|list| {
        let mut head: *mut Backing = ptr::null_mut();
        let mut tail = &raw mut head;
        let mut slot = &raw mut list.head;
        // SAFETY: only list links are touched under the spin lock. No allocation,
        // sleepable cleanup or callbacks until the selected buffers are detached.
        unsafe {
            while !(*slot).is_null() {
                let raw = *slot;
                if (*raw).gpu_id != gpu_id {
                    slot = &raw mut (*raw).next;
                    continue;
                }
                *slot = (*raw).next;
                *tail = raw;
                tail = &raw mut (*raw).next;
            }
            *tail = ptr::null_mut();
        }
        head
    });
    // SAFETY: this detached batch is exclusively owned. The retained list
    // acquires a device reference before the PCI lease is put.
    unsafe {
        while !batch.is_null() {
            let raw = batch;
            batch = (*raw).next;
            (*raw).next = ptr::null_mut();
            if retain {
                let lease = (*raw).pci.take();
                retained_native::retain(
                    &raw mut (*raw).retained,
                    (*raw).dev.as_ptr(),
                    Owner::Sleep(raw),
                );
                if let Some(pci) = lease {
                    pci::nv_rs_pci_put(pci.as_ptr());
                }
            } else {
                drop(KBox::from_raw(raw));
            }
        }
    }
}

/// The GSP stop confirmed DMA is no longer possible.
pub(crate) fn after_gsp_stop(gpu_id: u32) {
    drain(gpu_id, false);
}

/// Without a confirmed stop, preserve mappings through the next verified FLR.
pub(crate) fn abandon_pci(gpu_id: u32) {
    drain(gpu_id, true);
}
