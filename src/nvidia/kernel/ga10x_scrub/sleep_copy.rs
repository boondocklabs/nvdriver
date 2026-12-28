//! Copies between video memory and the system memory that keeps it during a sleep, on the scrubber's channel.
use super::*;
use crate::kernel_vec::AutoKernelVec;
use nv_rs_core::rmapi::backing_set::{self, BackingSet};
use nv_rs_core::rmapi::memory::Extent;
use nv_rs_core::rmapi::page_set::{self, PAGE};

use crate::sleep_buffer_native::SleepBuffer;

fn allocate(g: &Ga10xGpu, bytes: u64) -> Result<SleepBuffer, i32> {
    // SAFETY: the RM node lock keeps this GPU's PCI adapter live.
    unsafe { SleepBuffer::new(g.pci, bytes) }
}

/// Copies the whole of `buffer` from (`save`) or to the video memory at `vram`, as [`copy_runs`] does.
pub(crate) fn copy(g: &mut Ga10xGpu, vram: u64, buffer: &SleepBuffer, save: bool) -> Result<(), i32> {
    let last = vram.checked_add(buffer.bytes).and_then(|end| end.checked_sub(1)).ok_or(EINVAL)?;
    copy_runs(g, core::iter::once(Extent { base: vram, last }), buffer, save)
}

/// Copies `runs` of video memory to `buffer` (`save`), where they lie one after the other, or back, and waits for the
/// end. On an error copies may still be under way.
#[inline(never)]
pub(crate) fn copy_runs(
    g: &mut Ga10xGpu,
    runs: impl Iterator<Item = Extent>,
    buffer: &SleepBuffer,
    save: bool,
) -> Result<(), i32> {
    if !is_active(g) {
        return Err(EINVAL);
    }
    buffer.sync(false);
    copy_sleep_chunks(g, runs, |index| buffer.chunk(index), save)?;
    buffer.sync(true);
    Ok(())
}

/// The used pages of the programs' memory.
struct UsedPages {
    heap: Extent,
    /// [`page_set`], allocated whole ahead of the save.
    pages: AutoKernelVec<u64>,
    /// For a [`BackingSet`], allocated with it.
    seen: AutoKernelVec<backing_set::Entry>,
}

impl UsedPages {
    /// None used yet. `None` without the memory. The caller holds the RM API node's lock.
    #[cfg(not(test))]
    fn new(heap: Extent) -> Option<Self> {
        let words = usize::try_from(page_set::words(heap.last - heap.base + 1)).ok()?;
        let mut pages = AutoKernelVec::new();
        // SAFETY: a zeroed `u64` is valid and needs no drop.
        let zeroed = unsafe { pages.0.reallocate_zeroed_with(words, |_, _| Some(words)) };
        // the programs' next `MORE_BYTES` are one backing a page at most
        // SAFETY: the caller's lock; nothing here refers to the node.
        let backings = unsafe { crate::rmapi_node::ga10x_used_video_backings() } + (MORE_BYTES / PAGE) as usize;
        let entries = backing_set::entries(backings)?;
        let mut seen = AutoKernelVec::new();
        // SAFETY: as for `pages`.
        let zeroed = zeroed && unsafe { seen.0.reallocate_zeroed_with(entries, |_, _| Some(entries)) };
        zeroed.then_some(Self { heap, pages, seen })
    }

    /// Finds the pages that are in use now, without an allocation, and returns their bytes. `None` when the programs
    /// made more allocations than [`Self::new`] left room for. The caller holds the RM API node's lock.
    fn fill(&mut self, gpu_id: u32) -> Option<u64> {
        let Extent { base, last } = self.heap;
        let set = self.pages.0.as_mut_slice();
        page_set::clear(set);
        // SAFETY: the caller's lock; nothing here refers to the node.
        let found = unsafe {
            let mut seen = BackingSet::new(self.seen.0.as_mut_slice());
            crate::rmapi_node::ga10x_visit_used_video(gpu_id, &mut seen, &mut |used| {
                let (first, end) = (used.base.max(base), used.last.min(last));
                first > end || page_set::insert(set, (first - base) / PAGE, (end - base) / PAGE)
            })
        };
        found.then(|| page_set::count(self.pages.0.as_slice()) * PAGE)
    }

    /// Their runs, in address order.
    fn runs(&self) -> impl Iterator<Item = Extent> + '_ {
        let mut from = 0;
        core::iter::from_fn(move || {
            let (first, last) = page_set::next_run(self.pages.0.as_slice(), from)?;
            from = last + 1;
            let last = (self.heap.base + last * PAGE + (PAGE - 1)).min(self.heap.last);
            Some(Extent { base: self.heap.base + first * PAGE, last })
        })
    }
}

/// The used video memory of a GPU whose GSP-RM has saved itself and stopped.
struct Saved {
    /// The runs of `used`, one after the other.
    client: SleepBuffer,
    used: UsedPages,
    /// The kernel side's area.
    area: SleepBuffer,
    /// Used up by the save.
    request: ga10x_gsp::HeapRequest,
    /// [`crate::ga10x::vid_pte_clears`] before the copy.
    pte_clears: u64,
}

/// What [`sleep`] saved for [`wake`].
struct Asleep(core::cell::UnsafeCell<Option<(u32, Saved)>>);
// SAFETY: used only under the RM API node's lock.
unsafe impl Sync for Asleep {}
static ASLEEP: Asleep = Asleep(core::cell::UnsafeCell::new(None));
/// The memory for it, from [`reserve`].
static RESERVED: Asleep = Asleep(core::cell::UnsafeCell::new(None));

/// The bytes of the kernel side's area; `None` when the video memory cannot be saved.
fn area_bytes(g: &Ga10xGpu) -> Option<u64> {
    let area = g.mem.int_top.saturating_sub(g.mem.int_floor);
    (g.mem.client_last >= g.mem.client_base && is_active(g) && !g.mem.zero_fb && area != 0 && !g.mem.any_lent())
        .then_some(area)
}

/// What the programs may still allocate between [`reserve`] and their freeze.
#[cfg(not(test))]
const MORE_BYTES: u64 = 256 << 20;

/// Allocates the memory for a [`sleep`] ahead of it, while the kernel can still make room, and before a hibernation
/// counts the pages of its image. Without it the GPU is not saved.
#[cfg(not(test))]
pub(crate) fn reserve(gpu_id: u32) {
    let sizes = {
        let _guard = crate::gsp_quarantine::NodeLockGuard::acquire();
        if reserved_for_other(gpu_id) {
            return;
        }
        crate::ga10x::get(gpu_id).and_then(|g| {
            let sizes = area_bytes(g).and_then(|area| {
                // under the lock: it is small, and the size of the save follows from it
                let mut used = UsedPages::new(Extent { base: g.mem.client_base, last: g.mem.client_last })?;
                let most = used.heap.last - used.heap.base + 1;
                let client = (used.fill(gpu_id)? + MORE_BYTES).min(most).next_multiple_of(PAGE);
                Some((used, client, area))
            });
            let Some(sizes) = sizes else {
                ga10x_gsp::error(
                    g.pci,
                    b"sleep: video memory cannot be saved (scrubber active, zero FB, lent by the heap), or none left to list it\0",
                    u64::from(is_active(g)),
                    u64::from(g.mem.zero_fb),
                    u64::from(g.mem.any_lent()),
                    0,
                );
                return None;
            };
            match g.sleep_reserve_gsp() {
                Ok(request) => Some((g.pci, sizes, request)),
                Err(e) => {
                    ga10x_gsp::error(g.pci, b"sleep: GSP-RM's save area not prepared (errno)\0", e as u64, 0, 0, 0);
                    None
                }
            }
        })
    };
    let Some((pci, (used, client, area), request)) = sizes else {
        return;
    };
    // Allocate outside RM, which the programs still need.
    // SAFETY: the caller keeps the GPU bound under the device lock throughout the reservation.
    let buffers = unsafe { (SleepBuffer::new(pci, client), SleepBuffer::new(pci, area)) };
    if let (Ok(client), Ok(area)) = buffers {
        let _guard = crate::gsp_quarantine::NodeLockGuard::acquire();
        // SAFETY: the lock is held.
        unsafe { *RESERVED.0.get() = Some((gpu_id, Saved { client, used, area, request, pte_clears: 0 })) };
    } else {
        ga10x_gsp::error(pci, b"sleep: too little free system memory for the save (bytes)\0", client, area, 0, 0);
    }
}

/// Whether the programs, now frozen, use more than [`reserve`] left room for: [`save`] would fail.
#[cfg(not(test))]
pub(crate) fn outgrown(gpu_id: u32) -> bool {
    let _guard = crate::gsp_quarantine::NodeLockGuard::acquire();
    // SAFETY: the lock is held.
    match unsafe { &mut *RESERVED.0.get() } {
        Some((id, saved)) if *id == gpu_id => saved.used.fill(gpu_id).is_none_or(|bytes| bytes > saved.client.bytes),
        _ => false,
    }
}

/// Gives back what [`reserve`] allocated and no sleep used.
#[cfg(not(test))]
pub(crate) fn unreserve(gpu_id: u32) {
    let _guard = crate::gsp_quarantine::NodeLockGuard::acquire();
    drop(take_reserved(gpu_id));
    if let Some(g) = crate::ga10x::get(gpu_id) {
        g.sleep_release_gsp();
    }
}

/// Whether the memory is reserved for another GPU, which is then the one that is saved. The caller holds the RM API
/// node's lock.
fn reserved_for_other(gpu_id: u32) -> bool {
    // SAFETY: the caller's lock.
    unsafe { &*RESERVED.0.get() }.as_ref().is_some_and(|(id, _)| *id != gpu_id)
}

/// The caller holds the RM API node's lock.
fn take_reserved(gpu_id: u32) -> Option<Saved> {
    // SAFETY: the caller's lock.
    unsafe { &mut *RESERVED.0.get() }.take_if(|(id, _)| *id == gpu_id).map(|(_, saved)| saved)
}

/// Pauses the programs, saves the used video memory and lets GSP-RM save itself. After an error the GPU has to be torn
/// down, which ends the programs.
#[inline(never)]
fn save(g: &mut Ga10xGpu) -> Result<Saved, i32> {
    let floor = g.mem.int_floor;
    let area_bytes = area_bytes(g).ok_or(EINVAL)?;
    if !g.sleep_ready {
        return Err(ga10x_gsp::EBUSY); // it did not get quiet before the freeze, or a program came later
    }
    let reserved = take_reserved(g.gpu_id).filter(|s| s.area.bytes == area_bytes);
    let Saved { client, mut used, mut area, mut request, .. } = reserved.ok_or(ENOMEM)?;
    // this allocates nothing: the programs are frozen, and a failure here would end them
    let bytes = used.fill(g.gpu_id).ok_or(ENOMEM)?;
    ga10x_gsp::note(
        g.pci,
        b"sleep: used memory of the programs (bytes, runs, bytes reserved, bytes of the kernel side)\0",
        bytes,
        used.runs().count() as u64,
        client.bytes,
        area_bytes,
    );
    if bytes > client.bytes {
        return Err(ENOMEM); // the programs took more after the reservation than it allows for
    }
    g.pause_user_channels(true)?;
    if let Err(e) = g.sleep_register_now(&mut request) {
        let _ = g.pause_user_channels(false);
        return Err(e);
    }
    let pte_clears = pte_clears(g.gpu_id);
    if pte_clears & 1 != 0 {
        // a PTE is being cleared right now: the copy could miss it, and the count would not change again
        let _ = g.pause_user_channels(false);
        return Err(ga10x_gsp::EBUSY);
    }
    let saved = copy_runs(g, used.runs(), &client, true).and_then(|()| copy(g, floor, &area, true));
    if let Err(e) = saved {
        client.abandon(g.gpu_id);
        area.abandon(g.gpu_id);
        let _ = g.pause_user_channels(false);
        return Err(e);
    }
    let stopped = crate::ga10x_events::sleep(g, true)
        .and_then(|()| g.sleep_kernel_channels(true))
        .and_then(|()| {
            // their state went to memory only now
            for page in g.sleep_channel_pages() {
                if page >= floor && page < floor + area_bytes {
                    g.mem.window_read_page(page, area.page(page - floor)?)?;
                }
            }
            Ok(())
        });
    if let Err(e) = stopped {
        let _ = g.sleep_kernel_channels(false);
        let _ = crate::ga10x_events::sleep(g, false);
        let _ = g.pause_user_channels(false);
        return Err(e);
    }
    g.sleep_gsp(true)?;
    Ok(Saved { client, used, area, request, pte_clears })
}

/// Puts the pages in use of the kernel side's area back. The BAR0 window takes 0.4 ms for a page, so only the top of the
/// area goes through it, where `bar1_identity` put the page tables of BAR1. The rest goes through BAR1 when a first page
/// written there arrives.
#[inline(never)]
fn restore_kernel_side(g: &mut Ga10xGpu, area: &mut SleepBuffer) -> Result<u64, i32> {
    const TOP: u64 = 4 << 20;
    let floor = g.mem.int_floor;
    let split = g.mem.int_top.saturating_sub(TOP).max(floor);
    let mut pages = 0;
    let mut from = split;
    while let Some(page) = g.mem.used_page_from(from) {
        g.mem.window_write_page(page, area.page(page - floor)?)?;
        pages += 1;
        from = page + 0x1000;
    }
    g.mem.fb_flush()?;
    g.mem.tlb_invalidate(0)?;
    let mut bar1 = None;
    from = floor;
    while let Some(page) = g.mem.used_page_from(from).filter(|&page| page < split) {
        let words = area.page(page - floor)?;
        if bar1 != Some(false) {
            g.mem.wr32_words(page, words);
        }
        if bar1.is_none() {
            g.mem.fb_flush()?;
            let mut arrived = g.mem.pt_window().is_some();
            for (i, &word) in words.iter().enumerate() {
                arrived &= g.mem.try_rd32(page + 4 * i as u64)? == word;
            }
            bar1 = Some(arrived);
        }
        if bar1 == Some(false) {
            g.mem.window_write_page(page, words)?;
        }
        pages += 1;
        from = page + 0x1000;
    }
    g.mem.fb_flush()?;
    ga10x_gsp::note(g.pci, b"sleep: kernel side through BAR1 (1 yes, 0 no)\0", u64::from(bar1 == Some(true)), 0, 0, 0);
    Ok(pages)
}

/// Boots GSP-RM from where it saved itself, puts the used video memory back and lets the programs go on. The kernel
/// side's area returns through the BAR0 window first: the page tables of BAR1 and the copy engine's channel are in it.
#[inline(never)]
fn restore(g: &mut Ga10xGpu, mut saved: Saved) -> Result<(), i32> {
    let t0 = ga10x_gsp::now_ns();
    g.sleep_gsp(false)?;
    let t1 = ga10x_gsp::now_ns();
    let pages = restore_kernel_side(g, &mut saved.area)?;
    let t2 = ga10x_gsp::now_ns();
    crate::ga10x_events::sleep(g, false)?;
    g.sleep_kernel_channels(false)?;
    if let Err(e) = copy_runs(g, saved.used.runs(), &saved.client, false) {
        saved.client.abandon(g.gpu_id);
        return Err(e);
    }
    let t3 = ga10x_gsp::now_ns();
    ga10x_gsp::note(
        g.pci,
        b"sleep: restored (kernel-side pages, us of GSP-RM's boot, us for them, us for the programs' memory)\0",
        pages,
        (t1 - t0) / 1000,
        (t2 - t1) / 1000,
        (t3 - t2) / 1000,
    );
    if saved.pte_clears != pte_clears(g.gpu_id) {
        return Err(crate::pci::ESTALE); // a restored table may map a page that the kernel has taken back
    }
    crate::ga10x::zero_heap_after_sleep(g);
    g.pause_user_channels(false)
}

fn pte_clears(gpu_id: u32) -> u64 {
    crate::ga10x::vid_pte_clears(gpu_id).load(core::sync::atomic::Ordering::SeqCst)
}

/// Save under the RM node lock and keep the complete image for [`wake`].
pub(crate) fn sleep(g: &mut Ga10xGpu, hibernate: bool) -> Result<(), i32> {
    // SAFETY: the caller's lock.
    let slot = unsafe { &mut *ASLEEP.0.get() };
    if slot.is_some() {
        return Err(EINVAL); // one GPU at a time
    }
    let t0 = ga10x_gsp::now_ns();
    g.sleep_kind(hibernate);
    match save(g) {
        Ok(saved) => {
            *slot = Some((g.gpu_id, saved));
            ga10x_gsp::note(
                g.pci,
                b"sleep: saved (us)\0",
                (ga10x_gsp::now_ns() - t0) / 1000,
                0,
                0,
                0,
            );
            Ok(())
        }
        Err(e) => {
            ga10x_gsp::error(
                g.pci,
                b"sleep: video memory not saved (errno)\0",
                e as u64,
                0,
                0,
                0,
            );
            Err(e)
        }
    }
}

/// Gives the memory back that holds the state of `gpu_id`, whose programs run on without it. A later [`wake`] fails, so
/// the GPU is restarted.
pub(crate) fn discard(gpu_id: u32) {
    // SAFETY: the caller holds the RM API node's lock.
    let slot = unsafe { &mut *ASLEEP.0.get() };
    if slot.as_ref().is_some_and(|(id, _)| *id == gpu_id) {
        *slot = None;
    }
}

/// After it: [`restore`], or without `powered` only gives the saved memory back. After an error the GPU has to be torn down.
pub(crate) fn wake(g: &mut Ga10xGpu, powered: bool) -> Result<(), i32> {
    g.sleep_powered_on();
    // SAFETY: the caller holds the RM API node's lock.
    let slot = unsafe { &mut *ASLEEP.0.get() };
    let saved = match slot.take() {
        Some((gpu_id, saved)) if gpu_id == g.gpu_id => saved,
        other => {
            *slot = other;
            return Err(EINVAL);
        }
    };
    if !powered {
        return Err(EIO);
    }
    match restore(g, saved) {
        Ok(()) => Ok(()),
        Err(e) => {
            ga10x_gsp::error(
                g.pci,
                b"sleep: not restored, the programs are lost (errno)\0",
                e as u64,
                0,
                0,
                0,
            );
            Err(e)
        }
    }
}

/// Writes a pattern to `bytes` of video memory at `vram` and reads it back into another buffer. The range must be free;
/// its contents are lost. False when a copy did not end or the words that came back are wrong: the channel may not be
/// used further.
#[inline(never)]
pub(crate) fn selftest(g: &mut Ga10xGpu, vram: u64, bytes: u64) -> bool {
    const SEED: u64 = 0x5afe_51ee_b000;
    let (mut out, mut back) = match (allocate(g, bytes), allocate(g, bytes)) {
        (Ok(out), Ok(back)) => (out, back),
        _ => {
            ga10x_gsp::error(
                g.pci,
                b"sleep copy self-test: no system memory, skipped\0",
                bytes,
                0,
                0,
                0,
            );
            return true;
        }
    };
    out.fill(SEED);
    back.fill(!SEED);
    let before = back.mismatches(SEED);
    let t0 = ga10x_gsp::now_ns();
    let restored = copy(g, vram, &out, false);
    let t1 = ga10x_gsp::now_ns();
    let saved = restored.and_then(|()| copy(g, vram, &back, true));
    let t2 = ga10x_gsp::now_ns();
    if let Err(e) = saved {
        ga10x_gsp::error(
            g.pci,
            b"sleep copy self-test: FAILED, copy did not end (errno, vram, bytes)\0",
            e as u64,
            vram,
            bytes,
            0,
        );
        out.abandon(g.gpu_id);
        back.abandon(g.gpu_id);
        return false;
    }
    let wrong = back.mismatches(SEED);
    ga10x_gsp::note(
        g.pci,
        b"sleep copy self-test: PASSED if 0 (wrong words after, words wrong before, us to VRAM, us from VRAM)\0",
        wrong,
        before,
        (t1 - t0) / 1000,
        (t2 - t1) / 1000,
    );
    wrong == 0
}
