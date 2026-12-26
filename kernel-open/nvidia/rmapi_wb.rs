// SPDX-License-Identifier: MIT
//! Split, write-back buddy runs retained for RM. Only the Linux callbacks use
//! the C ABI. The pool mutex protects the lists and policy together.
use super::super::page_layout::physical;
use super::{direct_address, nv_rs_sysmem_pool_lock, PoolLock, PAGE_SIZE};
use core::{
    mem, ptr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b,
};
#[path = "wb_policy.rs"]
mod policy;
#[path = "page_ref.rs"]
mod refs;

/// The pool mutex protects both ownership transitions. The run remains
/// live until after the matching debit, including on reclaim and unload.
#[cfg(nv_rs_wb_accounting)]
unsafe fn account(head: *mut b::page, delta: isize) {
    #[cfg(CONFIG_NUMA)]
    let node = {
        let Some(head) = ptr::NonNull::new(head) else {
            return;
        };
        // SAFETY: the pool owns every page of the run. A live page is
        // necessarily on a valid node, which cannot go offline under it.
        let page = unsafe { kernel::page::BorrowedPage::from_raw(head) };
        let Ok(nid) = usize::try_from(page.nid()) else {
            return;
        };
        let nodes = (&raw const b::node_data).cast::<*mut b::pglist_data>();
        unsafe { nodes.wrapping_add(nid).read() }
    };
    #[cfg(not(CONFIG_NUMA))]
    let node = {
        let _ = head;
        &raw mut b::contig_page_data
    };
    if !node.is_null() {
        unsafe {
            b::mod_node_page_state(node, b::node_stat_item_NR_KERNEL_MISC_RECLAIMABLE, delta)
        };
    }
}

struct Chunk {
    head: *mut b::page,
    next: *mut Chunk,
}
struct Pool {
    policy: policy::Policy,
    heads: [*mut Chunk; policy::MAX + 1],
}
static mut POOL: Pool = Pool {
    policy: policy::Policy::new(),
    heads: [ptr::null_mut(); policy::MAX + 1],
};
static PAGES: AtomicU64 = AtomicU64::new(0);
static LIMIT: AtomicI32 = AtomicI32::new(-1);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static mut SHRINKER: *mut b::shrinker = ptr::null_mut();

pub(crate) fn pages() -> u64 {
    PAGES.load(Ordering::Acquire)
}

fn locked<R>(_guard: PoolLock, f: impl FnOnce(&mut Pool) -> R) -> R {
    // SAFETY: the guard is consumed here and the borrow cannot outlive it.
    f(unsafe { &mut *(&raw mut POOL) })
}

impl Pool {
    fn cap(&self) -> u64 {
        if ACTIVE.load(Ordering::Acquire) {
            self.policy
                .limit(LIMIT.load(Ordering::Relaxed), b::PAGE_SHIFT)
        } else {
            0
        }
    }
    fn take(&mut self, limit: usize, min_order: usize) -> Option<(KBox<Chunk>, usize)> {
        for order in (min_order..=policy::MAX).rev() {
            let count = 1usize << order;
            let slot = &mut self.heads[order];
            if count <= limit && !slot.is_null() {
                // Each linked pointer is the unique owner transferred by put.
                let item = unsafe { KBox::from_raw(*slot) };
                *slot = item.next;
                #[cfg(nv_rs_wb_accounting)]
                unsafe {
                    account(item.head, -(count as isize))
                };
                PAGES.fetch_sub(count as u64, Ordering::Release);
                return Some((item, count));
            }
        }
        None
    }
}

fn put(head: *mut b::page, count: usize) -> bool {
    // Allocate metadata before taking the mutex. Reclaim may call our scan.
    let Ok(mut item) = KBox::new(
        Chunk {
            head,
            next: ptr::null_mut(),
        },
        GFP_KERNEL,
    ) else {
        return false;
    };
    locked(PoolLock::lock(), |pool| {
        if pages().saturating_add(count as u64) > pool.cap() {
            return false;
        }
        let slot = &mut pool.heads[count.trailing_zeros() as usize];
        item.next = *slot;
        *slot = KBox::into_raw(item);
        #[cfg(nv_rs_wb_accounting)]
        unsafe {
            account(head, count as isize)
        };
        PAGES.fetch_add(count as u64, Ordering::Release);
        true
    })
}

/// The caller owns every split page and has already unmapped DMA. Compact
/// pages that cannot be retained into the prefix for the order-zero path.
pub(crate) unsafe fn retain(input: &mut [*mut b::page]) -> usize {
    if input.len() < 1 << policy::MIN
        || !ACTIVE.load(Ordering::Acquire)
        || locked(PoolLock::lock(), |pool| pool.cap() <= pages())
    {
        return input.len();
    }
    let mut left = 0;
    let mut i = 0;
    while i < input.len() {
        let head = input[i];
        let base = physical(head);
        let addr = direct_address(head).addr();
        let count = policy::span(base >> b::PAGE_SHIFT, input.len() - i, |j| {
            let page = input[i + j];
            if page.is_null()
                || page != head.wrapping_add(j)
                || addr == 0
                || physical(page) != base.wrapping_add(j * PAGE_SIZE)
                || direct_address(page).addr() != addr.wrapping_add(j * PAGE_SIZE)
            {
                return false;
            }
            // No compound pages or outstanding pins may enter a reusable run.
            unsafe {
                ptr::read_volatile(&raw const (*page).flags.f) & (1 << b::pageflags_PG_head) == 0
                    && refs::compound_head(page) == page
                    && refs::folio_refcount(page).is_some_and(|r| r.load(Ordering::Relaxed) == 1)
            }
        });
        if count != 0 {
            if put(head, count) {
                i += count;
                continue;
            }
            // A full pool or failed metadata allocation ends this admission.
            // Preserve the remaining order-zero pages without repeated scans.
            while i < input.len() {
                input[left] = input[i];
                i += 1;
                left += 1;
            }
            break;
        }
        input[left] = head;
        left += 1;
        i += 1;
    }
    left
}

/// Transfer ownership into an unpublished allocation. The caller must scrub
/// the full returned prefix before making the allocation visible.
pub(super) unsafe fn pop(out: *mut *mut b::page, limit: usize) -> usize {
    unsafe { pop_from(out, limit, policy::MIN) }
}

/// Only take complete 2 MiB runs before attempting fresh order-9 allocations.
pub(super) unsafe fn pop_large(out: *mut *mut b::page, limit: usize) -> usize {
    unsafe { pop_from(out, limit, policy::MAX) }
}

unsafe fn pop_from(out: *mut *mut b::page, limit: usize, min_order: usize) -> usize {
    let mut used = 0;
    while limit - used >= 1 << min_order && pages() != 0 {
        let Some((item, count)) = locked(PoolLock::lock(), |pool| pool.take(limit - used, min_order)) else {
            break;
        };
        for j in 0..count {
            unsafe { out.add(used + j).write(item.head.add(j)) }
        }
        used += count;
    }
    used
}

fn release(item: KBox<Chunk>, count: usize) {
    // All pages were split before admission. Free them individually.
    for j in 0..count {
        unsafe { b::__free_pages(item.head.add(j), 0) }
    }
}

pub(super) fn trim(target: u64) {
    while pages() > target {
        let Some((item, count)) = locked(PoolLock::lock(), |pool| {
            if pages() > target {
                pool.take(usize::MAX, policy::MIN)
            } else {
                None
            }
        }) else {
            break;
        };
        release(item, count);
    }
}

pub(crate) fn set_limit(mb: i32) {
    LIMIT.store(mb, Ordering::Release);
    if ACTIVE.load(Ordering::Acquire) {
        trim(locked(PoolLock::lock(), |pool| pool.cap()))
    }
}

pub(crate) fn observe(minor: u32, boot: Option<u32>) {
    let cap = locked(PoolLock::lock(), |pool| {
        pool.policy.observe(minor, boot);
        pool.cap()
    });
    trim(cap);
}

unsafe extern "C" fn count(_: *mut b::shrinker, _: *mut b::shrink_control) -> usize {
    match pages() {
        0 => b::SHRINK_EMPTY as usize,
        n => n as usize,
    }
}

unsafe extern "C" fn scan(_: *mut b::shrinker, sc: *mut b::shrink_control) -> usize {
    let Some(sc) = (unsafe { sc.as_mut() }) else {
        return 0;
    };
    if sc.nr_to_scan == 0 {
        return 0;
    }
    if sc.gfp_mask & (1 << b::___GFP_DIRECT_RECLAIM_BIT) == 0 {
        return b::SHRINK_STOP as usize;
    }
    let mut freed = 0;
    while freed < sc.nr_to_scan {
        if unsafe { b::mutex_trylock(&raw mut nv_rs_sysmem_pool_lock) } == 0 {
            return if freed == 0 {
                b::SHRINK_STOP as usize
            } else {
                freed
            };
        }
        let Some((item, n)) = locked(PoolLock, |pool| pool.take(usize::MAX, policy::MIN)) else {
            break;
        };
        release(item, n);
        freed += n;
    }
    freed
}

pub(crate) fn init(abi: u32, profile: &[u8]) {
    let major = if crate::gsp_native::gsp_enabled() {
        policy::major(profile)
    } else {
        abi
    };
    locked(PoolLock::lock(), |pool| pool.policy.major = major);
    // Registration and exit are serialized by the module lifecycle.
    unsafe {
        let s = b::shrinker_alloc(0, c"nv-rs-wb-ho-pool".as_ptr().cast());
        if s.is_null() {
            return;
        }
        (*s).seeks = b::DEFAULT_SEEKS as i32;
        (*s).count_objects = Some(count);
        (*s).scan_objects = Some(scan);
        SHRINKER = s;
        b::shrinker_register(s);
        ACTIVE.store(true, Ordering::Release);
    }
}

pub(super) fn exit() {
    ACTIVE.store(false, Ordering::Release);
    let s = unsafe { mem::replace(&mut *(&raw mut SHRINKER), ptr::null_mut()) };
    if !s.is_null() {
        unsafe { b::shrinker_free(s) }
    }
    trim(0);
}
