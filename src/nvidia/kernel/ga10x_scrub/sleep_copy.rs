//! Copies between video memory and the system memory that keeps it during a sleep, on the scrubber's channel.
use super::*;
use crate::sleep_buffer_native::SleepBuffer;

fn allocate(g: &Ga10xGpu, bytes: u64) -> Result<SleepBuffer, i32> {
    // SAFETY: the RM node lock keeps this GPU's PCI adapter live.
    unsafe { SleepBuffer::new(g.pci, bytes) }
}

/// Copies the whole of `buffer` from (`save`) or to the video memory at `vram`, and waits for the end. On an error
/// copies may still be under way.
#[inline(never)]
pub(crate) fn copy(g: &mut Ga10xGpu, vram: u64, buffer: &SleepBuffer, save: bool) -> Result<(), i32> {
    if !is_active(g) {
        return Err(EINVAL);
    }
    buffer.sync(false);
    let (mut done, mut index) = (0u64, 0usize);
    while done < buffer.bytes {
        let (dma, chunk) = buffer.chunk(index).ok_or(EINVAL)?;
        let chunk = chunk.min(buffer.bytes - done);
        if chunk == 0 {
            return Err(EINVAL);
        }
        drain_for(g, 1)?;
        let seq = g.scrub.last_submit.wrapping_add(1).max(1);
        // SAFETY: `&mut Ga10xGpu` under the RM API lock serializes `SCRUB_PB_WORDS`.
        let words = unsafe { &mut *core::ptr::addr_of_mut!(SCRUB_PB_WORDS) };
        let push = ce::encode_vram_sysmem_copy_push(vram + done, dma, save, chunk, SCRUB_SEM_VA, seq, words);
        let (dwords, covered) = push.ok_or(EINVAL)?;
        if covered != chunk {
            return Err(EINVAL);
        }
        submit_push(g, dwords, seq)?;
        done += chunk;
        index += 1;
    }
    wait_seq(g, g.scrub.last_submit, SCRUB_TIMEOUT_US)?;
    buffer.sync(true);
    Ok(())
}

/// All video memory of a GPU whose GSP-RM has saved itself and stopped.
struct Saved {
    client: SleepBuffer,
    /// The kernel side's area.
    area: SleepBuffer,
    /// [`crate::ga10x::vid_pte_clears`] before the copy.
    pte_clears: u64,
}

/// What [`sleep`] saved for [`wake`].
struct Asleep(core::cell::UnsafeCell<Option<(u32, Saved)>>);
// SAFETY: used only under the RM API node's lock.
unsafe impl Sync for Asleep {}
static ASLEEP: Asleep = Asleep(core::cell::UnsafeCell::new(None));

/// Pauses the programs, saves all video memory and lets GSP-RM save itself. After an error the GPU has to be torn down,
/// which ends the programs.
#[inline(never)]
fn save(g: &mut Ga10xGpu) -> Result<Saved, i32> {
    let (base, last, floor) = (g.mem.client_base, g.mem.client_last, g.mem.int_floor);
    let area_bytes = g.mem.int_top.saturating_sub(floor);
    if last < base || !is_active(g) || g.mem.zero_fb || area_bytes == 0 || g.mem.any_lent() {
        return Err(EINVAL);
    }
    if !g.sleep_ready {
        return Err(ga10x_gsp::EBUSY); // it did not get quiet before the freeze, or a program came later
    }
    let bytes = (last - base + 1) & !0xfff;
    let client = allocate(g, bytes)?;
    let mut area = allocate(g, area_bytes)?;
    g.pause_user_channels(true)?;
    if let Err(e) = g.sleep_register_now() {
        let _ = g.pause_user_channels(false);
        return Err(e);
    }
    let pte_clears = pte_clears(g.gpu_id);
    if pte_clears & 1 != 0 {
        // a PTE is being cleared right now: the copy could miss it, and the count would not change again
        let _ = g.pause_user_channels(false);
        return Err(ga10x_gsp::EBUSY);
    }
    let saved = copy(g, base, &client, true).and_then(|()| copy(g, floor, &area, true));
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
    Ok(Saved { client, area, pte_clears })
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

/// Boots GSP-RM from where it saved itself, puts all video memory back and lets the programs go on. The kernel side's
/// area returns through the BAR0 window first: the page tables of BAR1 and the copy engine's channel are in it.
#[inline(never)]
fn restore(g: &mut Ga10xGpu, mut saved: Saved) -> Result<(), i32> {
    let t0 = ga10x_gsp::now_ns();
    g.sleep_gsp(false)?;
    let t1 = ga10x_gsp::now_ns();
    let pages = restore_kernel_side(g, &mut saved.area)?;
    let t2 = ga10x_gsp::now_ns();
    crate::ga10x_events::sleep(g, false)?;
    g.sleep_kernel_channels(false)?;
    let base = g.mem.client_base;
    if let Err(e) = copy(g, base, &saved.client, false) {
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
    g.pause_user_channels(false)
}

fn pte_clears(gpu_id: u32) -> u64 {
    crate::ga10x::vid_pte_clears(gpu_id).load(core::sync::atomic::Ordering::SeqCst)
}

/// Save under the RM node lock and keep the complete image for [`wake`].
pub(crate) fn sleep(g: &mut Ga10xGpu) -> Result<(), i32> {
    // SAFETY: the caller's lock.
    let slot = unsafe { &mut *ASLEEP.0.get() };
    if slot.is_some() {
        return Err(EINVAL); // one GPU at a time
    }
    let t0 = ga10x_gsp::now_ns();
    match save(g) {
        Ok(saved) => {
            *slot = Some((g.gpu_id, saved));
            ga10x_gsp::note(g.pci, b"sleep: saved (us)\0", (ga10x_gsp::now_ns() - t0) / 1000, 0, 0, 0);
            Ok(())
        }
        Err(e) => {
            ga10x_gsp::error(g.pci, b"sleep: video memory not saved (errno)\0", e as u64, 0, 0, 0);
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
            ga10x_gsp::error(g.pci, b"sleep: not restored, the programs are lost (errno)\0", e as u64, 0, 0, 0);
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
            ga10x_gsp::error(g.pci, b"sleep copy self-test: no system memory, skipped\0", bytes, 0, 0, 0);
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
        ga10x_gsp::error(g.pci, b"sleep copy self-test: FAILED, copy did not end (errno, vram, bytes)\0", e as u64, vram, bytes, 0);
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
