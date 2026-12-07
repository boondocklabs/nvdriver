// SPDX-License-Identifier: MIT

//! Private Turing copy-engine channel for clearing newly allocated VRAM.

use super::{fw, ga10x_gsp, put_memdesc, vas_kernel_side, vas_release, Ga10xGpu, CHID_MIN};
use nv_rs_core::gpu::{chip_arch::ArchFamily, gv100_ce_scrub as ce};

unsafe extern "C" {
    fn nv_rs_ga10x_route_trace() -> bool;
}

fn trace(gpu: &Ga10xGpu, stage: &'static [u8], phys: u64, bytes: u64) {
    if unsafe { nv_rs_ga10x_route_trace() } {
        ga10x_gsp::note(gpu.pci, stage, phys, bytes, 0, 0);
    }
}

const CLIENT: u32 = 0xc1e0_f002;
const DEVICE: u32 = 0xcaf1_0000;
const VAS: u32 = 0xcaf1_0001;
const GROUP: u32 = 0xcaf1_0002;
const CHANNEL: u32 = 0xcaf1_0003;
const COPY: u32 = 0xcaf1_0004;
const COPY_ENGINE: u32 = 9;
const COPY_CLASS: u32 = 0xc5b5;
const CHANNEL_CLASS: u32 = 0xc46f;
const DOORBELL: u32 = 0xbb_0090;

const PAGE: u64 = 0x1000;
const INSTANCE: u64 = 0;
const USERD: u64 = PAGE;
const RING: u64 = 2 * PAGE;
const PUSH: u64 = 3 * PAGE;
const SEMAPHORE: u64 = 4 * PAGE;
const SELF_TEST: u64 = 5 * PAGE;
const BUFFER_BYTES: u64 = 6 * PAGE;
const RING_VA: u64 = 0x1_3000_0000;
const PUSH_VA: u64 = RING_VA + PAGE;
const SEMAPHORE_VA: u64 = PUSH_VA + PAGE;
const RING_ENTRIES: u32 = 32;

/// Zero is the uninitialized state stored in the zeroed GPU owner.
pub(crate) struct Scrubber {
    vid: u64,
    method: u64,
    method_bytes: u64,
    chid: u32,
    put: u32,
    sequence: u32,
    clean_start: u64,
    clean_end: u64,
    client: bool,
    ready: bool,
    disabled: bool,
    pending: bool,
    ahead: (u64, u64),
    clean: ce::CleanVideoRanges,
}

fn check(gpu: &Ga10xGpu, stage: &'static [u8], status: u32) -> Result<(), i32> {
    if status == 0 {
        return Ok(());
    }
    ga10x_gsp::error(gpu.pci, stage, u64::from(status), 0, 0, 0);
    Err(ga10x_gsp::EIO)
}

#[inline(never)]
fn prepare(gpu: &mut Ga10xGpu) -> Result<(), i32> {
    let engine = super::nv2080_to_rm_engine_type(COPY_ENGINE).ok_or(ga10x_gsp::EINVAL)?;
    if !gpu.runlist_valid.get(engine).copied().unwrap_or(false) {
        return Err(ga10x_gsp::EINVAL);
    }
    let chid = gpu
        .objs
        .free_chid(1)
        .filter(|&i| i < CHID_MIN)
        .ok_or(ga10x_gsp::ENOMEM)?;
    gpu.objs.chid_set(chid, true);
    gpu.scrubber.chid = chid as u32;
    gpu.scrubber.vid = gpu.mem.alloc(BUFFER_BYTES, PAGE).ok_or(ga10x_gsp::ENOMEM)?;

    let mut size = [0; 4];
    let status = gpu.rm_control(
        gpu.mem.info.client,
        gpu.mem.info.subdevice,
        0x2080_2a08,
        &mut size,
    )?;
    check(gpu, b"scrub: method buffer size rejected\0", status)?;
    let size = u64::from(u32::from_le_bytes(size));
    if size == 0 || size > 0x4_0000 {
        return Err(ga10x_gsp::EINVAL);
    }
    gpu.scrubber.method = gpu.sys.alloc(size)?;
    gpu.scrubber.method_bytes = size;
    let mut params = crate::ga10x_mem::params(0x170)?;
    let bytes = params.get();
    let malformed = |_| ga10x_gsp::EINVAL;

    let root = &mut bytes[..120];
    fw::zero(root);
    fw::wr32(root, 0, CLIENT).map_err(malformed)?;
    fw::wr32(root, 4, u32::MAX).map_err(malformed)?;
    // A lost reply might still leave the client active on the firmware.
    gpu.scrubber.client = true;
    let status = gpu.rm_alloc(CLIENT, 0, CLIENT, 0, root)?;
    if status != 0 {
        gpu.scrubber.client = false;
    }
    check(gpu, b"scrub: private client rejected\0", status)?;
    for (handle, class) in [(DEVICE, 0x80), (VAS, 0x90f1)] {
        let object = &mut bytes[..0x38];
        fw::zero(object);
        let parent = if handle == DEVICE { CLIENT } else { DEVICE };
        let status = gpu.rm_alloc(CLIENT, parent, handle, class, object)?;
        check(
            gpu,
            b"scrub: private device or address space rejected\0",
            status,
        )?;
    }
    let (status, root) = vas_kernel_side(gpu, CLIENT, VAS, 0)?;
    check(gpu, b"scrub: private page tables rejected\0", status)?;
    let vid = gpu.scrubber.vid;
    for (va, offset) in [(RING_VA, RING), (PUSH_VA, PUSH), (SEMAPHORE_VA, SEMAPHORE)] {
        gpu.mem.map4k(root, va, vid.wrapping_add(offset), false)?;
    }
    gpu.mem.fb_flush()?;
    gpu.mem.tlb_invalidate(root)?;

    let p = &mut bytes[..0x170];
    fw::zero(p);
    fw::wr64(p, 8, RING_VA).map_err(malformed)?;
    fw::wr32(p, 0x10, RING_ENTRIES).map_err(malformed)?;
    let chid = chid as u32;
    fw::wr32(
        p,
        0x14,
        (1 << 21) | ((chid / 8) << 12) | ((chid % 8) << 8) | (1 << 5),
    )
    .map_err(malformed)?;
    fw::wr32(p, 0x1c, VAS).map_err(malformed)?;
    fw::wr32(p, 0x80, COPY_ENGINE).map_err(malformed)?;
    put_memdesc(p, 0x90, vid.wrapping_add(INSTANCE), PAGE, 2, 1)?;
    put_memdesc(p, 0xa8, vid.wrapping_add(USERD), 0x200, 2, 1)?;
    put_memdesc(p, 0xc0, vid.wrapping_add(INSTANCE), 0x200, 2, 1)?;
    put_memdesc(p, 0xd8, gpu.scrubber.method, size, 1, 0)?;
    fw::wr32(p, 0xf0, GROUP).map_err(malformed)?;
    fw::wr32(p, 0xf4, 0x16).map_err(malformed)?; // kernel privilege, no error notifiers
    let status = gpu.rm_alloc(CLIENT, DEVICE, CHANNEL, CHANNEL_CLASS, p)?;
    check(gpu, b"scrub: private copy channel rejected\0", status)?;
    let status = gpu.rm_alloc(CLIENT, CHANNEL, COPY, COPY_CLASS, &mut [])?;
    check(gpu, b"scrub: private copy object rejected\0", status)?;
    let status = gpu.rm_control(CLIENT, CHANNEL, 0xa06f_0103, &mut [1, 0, 0])?;
    check(
        gpu,
        b"scrub: private copy channel scheduling rejected\0",
        status,
    )?;

    let test = vid.wrapping_add(SELF_TEST);
    gpu.mem.wr32(test, 0x9be7_e212);
    gpu.mem.wr32(test.wrapping_add(PAGE - 4), 0xead0_4889);
    submit(gpu, test, PAGE)?;
    if gpu.mem.rd32(test) != 0 || gpu.mem.rd32(test.wrapping_add(PAGE - 4)) != 0 {
        return Err(ga10x_gsp::EIO);
    }
    gpu.scrubber.ready = true;
    ga10x_gsp::note(
        gpu.pci,
        b"scrub: private Turing copy channel ready\0",
        u64::from(chid),
        0,
        0,
        0,
    );
    Ok(())
}

#[inline(never)]
fn submit(gpu: &mut Ga10xGpu, phys: u64, bytes: u64) -> Result<(), i32> {
    kick(gpu, phys, bytes)?;
    wait(gpu)
}

#[inline(never)]
fn kick(gpu: &mut Ga10xGpu, phys: u64, bytes: u64) -> Result<(), i32> {
    let engine = super::nv2080_to_rm_engine_type(COPY_ENGINE).ok_or(ga10x_gsp::EINVAL)?;
    let scrub = &mut gpu.scrubber;
    let seq = scrub.sequence.wrapping_add(1);
    let mut space = crate::ga10x_mem::params(256)?;
    // params uses zeroed kernel heap storage, aligned for the command words.
    let push =
        unsafe { core::slice::from_raw_parts_mut(space.get().as_mut_ptr().cast::<u32>(), 64) };
    push[0] = ce::method_inc(ce::SUBCH_CE, 0, 1);
    push[1] = COPY_CLASS;
    let (dwords, covered) =
        ce::encode_memset_zero_push(phys, bytes, SEMAPHORE_VA, seq, &mut push[2..])
            .ok_or(ga10x_gsp::EINVAL)?;
    if covered != bytes {
        return Err(ga10x_gsp::EINVAL);
    }
    let dwords = dwords.wrapping_add(2);
    let sem = scrub.vid.wrapping_add(SEMAPHORE);
    gpu.mem.wr32(sem, !seq);
    gpu.mem
        .wr32_words(scrub.vid.wrapping_add(PUSH), &push[..dwords]);
    let slot = scrub
        .vid
        .wrapping_add(RING)
        .wrapping_add(u64::from(scrub.put) * 8);
    let [lower, upper] = ce::encode_gpfifo_entry(PUSH_VA, dwords as u32);
    gpu.mem.wr32(slot, lower);
    // Turing has no PRIV_KERNEL bit in the GPFIFO entry (clc46f.h).
    gpu.mem.wr32(slot.wrapping_add(4), upper & !(1 << 8));
    gpu.mem.fb_flush()?;

    // Once PUT is visible, no CPU fallback or reuse is permitted until the
    // semaphore completes or GSP-RM confirms the private client is gone.
    scrub.pending = true;
    scrub.put = scrub.put.wrapping_add(1) & (RING_ENTRIES - 1);
    scrub.sequence = seq;
    gpu.mem
        .wr32(scrub.vid.wrapping_add(USERD + 0x8c), scrub.put);
    let _ = gpu.mem.rd32(scrub.vid.wrapping_add(USERD + 0x8c));
    gpu.mem.regs.wr(
        DOORBELL,
        (u32::from(gpu.runlist[engine]) << 16) | scrub.chid,
    );
    Ok(())
}

fn completed(gpu: &Ga10xGpu) -> bool {
    gpu.mem.rd32(gpu.scrubber.vid.wrapping_add(SEMAPHORE)) == gpu.scrubber.sequence
}

fn wait(gpu: &mut Ga10xGpu) -> Result<(), i32> {
    if !ga10x_gsp::poll_sleep(20_000, || completed(gpu)) {
        return Err(ga10x_gsp::ETIMEDOUT);
    }
    gpu.scrubber.pending = false;
    Ok(())
}

/// Keep the objects and any in-flight write quarantined until teardown if
/// GSP-RM cannot confirm the private client has been freed.
pub(crate) fn retire(gpu: &mut Ga10xGpu) -> bool {
    gpu.scrubber.ready = false;
    gpu.scrubber.disabled = true;
    gpu.scrubber.ahead = (0, 0);
    if gpu.scrubber.client {
        if gpu.rm_free(CLIENT, 0, CLIENT) != Ok(0) {
            return false;
        }
        gpu.scrubber.client = false;
    }
    gpu.scrubber.pending = false;
    if let Some(index) = gpu
        .objs
        .vas
        .iter()
        .position(|v| v.client == CLIENT && v.handle == VAS)
    {
        vas_release(gpu, index);
    }
    if gpu.scrubber.vid != 0 {
        gpu.mem.free(gpu.scrubber.vid, BUFFER_BYTES);
        gpu.scrubber.vid = 0;
    }
    if gpu.scrubber.method != 0 {
        gpu.sys.free(gpu.scrubber.method, gpu.scrubber.method_bytes);
        gpu.scrubber.method = 0;
    }
    if gpu.scrubber.chid != 0 {
        gpu.objs.chid_set(gpu.scrubber.chid as usize, false);
        gpu.scrubber.chid = 0;
    }
    true
}

pub(super) fn retains_vas(gpu: &Ga10xGpu, client: u32, handle: u32) -> bool {
    gpu.scrubber.client && client == CLIENT && handle == VAS
}

/// Allocation may publish VRAM only after an unresolved scrub is retired.
pub(crate) fn recover(gpu: &mut Ga10xGpu) -> bool {
    if !gpu.scrubber.pending {
        return true;
    }
    if gpu.scrubber.ahead.0 != gpu.scrubber.ahead.1 && wait(gpu).is_ok() {
        finish_ahead(gpu);
        return true;
    }
    retire(gpu)
}

fn finish_ahead(gpu: &mut Ga10xGpu) {
    let (start, end) = gpu.scrubber.ahead;
    gpu.scrubber.ahead = (0, 0);
    gpu.scrubber.pending = false;
    gpu.scrubber.clean.insert(start, end);
}

/// Preclear a fully released allocation if the private channel is available.
/// Background clearing never starts a new private channel or waits in free.
pub(crate) fn clear_released(gpu: &mut Ga10xGpu, phys: u64, bytes: u64) {
    if !gpu.scrubber.ready
        || !(0x1_0000..=0x200_0000).contains(&bytes)
        || (phys | bytes) & (PAGE - 1) != 0
    {
        return;
    }
    let Some(end) = phys
        .checked_add(bytes)
        .filter(|&end| phys >= gpu.mem.info.heap_base && end - 1 <= gpu.mem.client_last)
    else {
        return;
    };
    if gpu.scrubber.pending {
        if gpu.scrubber.ahead.0 == gpu.scrubber.ahead.1 || !completed(gpu) {
            return;
        }
        finish_ahead(gpu);
    }
    if kick(gpu, phys, bytes).is_ok() {
        gpu.scrubber.ahead = (phys, end);
        trace(gpu, b"scrub: clearing released VRAM\0", phys, bytes);
    }
}

/// Invalidate clean-cache entries before a VRAM allocation is published.
pub(crate) fn consume_clear(gpu: &mut Ga10xGpu, phys: u64, bytes: u64) -> bool {
    let Some(end) = phys.checked_add(bytes) else {
        return false;
    };
    gpu.scrubber.ready && bytes != 0 && gpu.scrubber.clean.consume(phys, end)
}

/// Clear an initial segment of the client heap before exposing it, as PMA does
/// during region initialization. The remainder is scrubbed on demand.
pub(crate) fn prepare_client_heap(gpu: &mut Ga10xGpu) -> Result<(), i32> {
    if gpu.boot_id().arch_family() != Some(ArchFamily::Turing) {
        return Ok(());
    }
    let start = gpu.mem.info.heap_base.next_multiple_of(PAGE);
    let end = (gpu.mem.client_last + 1) & !(PAGE - 1);
    let bytes = end.saturating_sub(start).min(2 * ce::MAX_CHUNK_BYTES);
    if zero(gpu, start, bytes)? {
        gpu.scrubber.clean_start = start;
        gpu.scrubber.clean_end = start + bytes;
    }
    Ok(())
}

/// Retire the touched part of the known-clean prefix before publishing an allocation.
pub(crate) fn consume_initial_clear(gpu: &mut Ga10xGpu, start: u64, bytes: u64) -> bool {
    let Some(end) = start.checked_add(bytes) else {
        return false;
    };
    let scrub = &mut gpu.scrubber;
    if end <= scrub.clean_start || start >= scrub.clean_end {
        return false;
    }
    let was_clean = start >= scrub.clean_start && end <= scrub.clean_end;
    scrub.clean_start = end.min(scrub.clean_end);
    was_clean
}

/// Returns false when the existing CPU fallback is safe.
pub(crate) fn zero(gpu: &mut Ga10xGpu, phys: u64, bytes: u64) -> Result<bool, i32> {
    if !recover(gpu) {
        return Err(ga10x_gsp::ETIMEDOUT);
    }
    let initially_clean = consume_initial_clear(gpu, phys, bytes);
    if consume_clear(gpu, phys, bytes) {
        trace(gpu, b"scrub: reusing cleared VRAM\0", phys, bytes);
        return Ok(true);
    }
    if initially_clean {
        return Ok(true);
    }
    if gpu.scrubber.disabled
        || gpu.boot_id().arch_family() != Some(ArchFamily::Turing)
        || bytes < 0x1_0000
        || (phys | bytes) & (PAGE - 1) != 0
        || phys
            .checked_add(bytes)
            .is_none_or(|end| end > gpu.mem.info.fb_length)
    {
        return Ok(false);
    }
    if !gpu.scrubber.ready {
        if let Err(error) = prepare(gpu) {
            ga10x_gsp::note(
                gpu.pci,
                b"scrub: private copy setup failed\0",
                error as u64,
                0,
                0,
                0,
            );
            // Setup submits only to private scratch, so fallback is safe even
            // if firmware still owns the scratch and its channel.
            let _ = retire(gpu);
            gpu.scrubber.pending = false;
            return Ok(false);
        }
    }
    let mut at = phys;
    let mut left = bytes;
    while left != 0 {
        // Keep each wait bounded even on a card running at idle clocks.
        let chunk = left.min(ce::MAX_CHUNK_BYTES);
        if let Err(error) = submit(gpu, at, chunk) {
            ga10x_gsp::error(
                gpu.pci,
                b"scrub: private copy failed\0",
                error as u64,
                0,
                0,
                0,
            );
            let pending = gpu.scrubber.pending;
            return if retire(gpu) || !pending {
                Ok(false)
            } else {
                Err(error)
            };
        }
        at += chunk;
        left -= chunk;
    }
    Ok(true)
}
