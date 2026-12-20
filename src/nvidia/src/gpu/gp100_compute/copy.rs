//! The dedicated GP100 CE0 channel shares the resident graphics address space.

use super::{
    detach, fifo, flush, invalidate_context_table, masked_write, publish, wait_register, Io,
    ResidentChannel, COHERENT_SYSTEM_PTE, PAGE, USERD_VA,
};
use crate::gpu::gv100_ce_scrub as ce;

pub(super) const SCRATCH_BYTES: u64 = 7 * PAGE;
const COPY_VA: u64 = 508 << 20;
const RING_VA: u64 = COPY_VA;
const PUSH_VA: u64 = RING_VA + PAGE;
const DONE_VA: u64 = PUSH_VA + PAGE;
const ZERO_VA: u64 = DONE_VA + PAGE;
const HOST_VA: u64 = DONE_VA + 2 * PAGE;
const RING_LOG2: u8 = 5;
const RING_ENTRIES: u32 = 1 << RING_LOG2;
const MARKER: u32 = 0xc0b5_0100;
const SYS_FLUSH: u32 = 0x100c10;
const ABASE: u32 = 0x800000;

pub(super) struct Channel {
    runlist: u64,
    ring: u64,
    push: u64,
    done: u64,
    id: u32,
    chid: u32,
    put: u32,
    old_control: u32,
    old_mask: u32,
    old_flush: u32,
    leaf: u64,
    root: u64,
}

pub(super) fn stop(io: &mut impl Io, slot: &mut Option<Channel>) -> Result<(), i32> {
    if let Some(copy) = slot.as_ref() {
        detach(io, copy.runlist, copy.id, copy.chid)?;
        io.write_reg(ABASE + 8 * copy.chid + 4, copy.old_control)?;
        masked_write(io, 0x2630, 1 << copy.id, copy.old_mask & (1 << copy.id))?;
        io.write_reg(SYS_FLUSH, copy.old_flush)?;
        store(io, copy.leaf + 8, 0)?;
        flush(io)?;
        invalidate_context_table(io, copy.root, false)?;
        *slot = None;
    }
    Ok(())
}

fn store(io: &mut impl Io, address: u64, value: u64) -> Result<(), i32> {
    io.write_vram(address, value as u32)?;
    io.write_vram(address + 4, (value >> 32) as u32)
}

impl ResidentChannel<'_> {
    pub const COPY_HOST_VA: u64 = HOST_VA;
    pub const COPY_DONE_VA: u64 = DONE_VA;
    pub const COPY_MARKER: u32 = MARKER;
    pub const COPY_ZERO_VA: u64 = ZERO_VA;

    /// Attach CE0 after installing the directional portal IOMMU grants.
    /// The caller keeps those grants and the private flush page pinned until
    /// `stop_copy` succeeds. The copy channel shares the resident VMM.
    pub fn start_copy(
        &mut self,
        io: &mut impl Io,
        host_iova: u64,
        host_pages: usize,
        flush_iova: u64,
    ) -> Result<(), i32> {
        if self.copy.is_some()
            || host_pages == 0
            || host_pages > 508
            || !host_iova.is_multiple_of(PAGE)
            || !flush_iova.is_multiple_of(PAGE)
            || host_iova
                .checked_add(host_pages as u64 * PAGE)
                .is_none_or(|end| end > 1 << 40)
            || flush_iova >= 1 << 40
        {
            return Err(-22);
        }
        let mut ptop = [0; 64];
        for (index, word) in ptop.iter_mut().enumerate() {
            *word = io.read_reg(0x22700 + index as u32 * 4)?;
        }
        let id = u32::from(
            fifo::pascal_copy_runlists(ptop)
                .and_then(|lists| lists[0])
                .ok_or(-19)?,
        );
        if id == 0 || io.read_reg(0x2284 + id * 8)? & 0x0010ffff != 0 {
            return Err(-16);
        }
        let mut available = None;
        for chid in 1..128 {
            if io.read_reg(ABASE + 8 * chid)? == 0 && io.read_reg(ABASE + 8 * chid + 4)? & 1 == 0 {
                available = Some(chid);
                break;
            }
        }
        let chid = available.ok_or(-16)?;
        let control = ABASE + 8 * chid + 4;
        let base = self.layout.end - SCRATCH_BYTES;
        let (instance, runlist, ring, push, done, zero, table) = (
            base,
            base + PAGE,
            base + 2 * PAGE,
            base + 3 * PAGE,
            base + 4 * PAGE,
            base + 5 * PAGE,
            base + 6 * PAGE,
        );
        let root = self.layout.instance + PAGE;
        let leaf = self.layout.instance + 4 * PAGE + (COPY_VA / (2 << 20)) * 16;
        if io.read_vram(leaf)? != 0 || io.read_vram(leaf + 8)? != 0 {
            return Err(-16);
        }
        let state = Channel {
            runlist,
            ring,
            push,
            done,
            id,
            chid,
            put: 0,
            old_control: io.read_reg(control)?,
            old_mask: io.read_reg(0x2630)?,
            old_flush: io.read_reg(SYS_FLUSH)?,
            leaf,
            root,
        };
        let userd = self.layout.userd + u64::from(chid) * 0x200;
        for (index, address) in [ring, push, done, zero].into_iter().enumerate() {
            store(io, table + index as u64 * 8, (address >> 4) | 1)?;
        }
        for index in 0..host_pages as u64 {
            let pte = ((host_iova + index * PAGE) >> 4) | 1 | COHERENT_SYSTEM_PTE;
            store(io, table + (4 + index) * 8, pte)?;
        }
        store(io, leaf + 8, (table >> 4) | 2)?;
        store(io, instance + 0x200, root | (1 << 10) | (1 << 11))?;
        store(io, instance + 0x208, (1u64 << 49) - 1)?;
        let ramfc = fifo::build_ramfc_init(RING_VA, RING_LOG2, userd, 0);
        for (offset, value) in [
            (0x08, ramfc.userd_lo),
            (0x0c, ramfc.userd_hi),
            (0x10, 0xface),
            (0x30, 0xffff_f902),
            (0x48, ramfc.gp_base_lo),
            (0x4c, ramfc.gp_base_hi),
            (0x84, 0x2040_0000),
            (0x94, 0x3000_0fff),
            (0x9c, 0x100),
            (0xac, 0x1f),
            (0xb8, 0xf800_0000),
            (0xe4, ramfc.hce_ctrl),
            (0xe8, chid),
            (0xf8, 0x1000_3080),
            (0xfc, 0x1000_0010),
        ] {
            io.write_vram(instance + offset, value)?;
        }
        let group = fifo::encode_pascal_runlist_tsg(chid, 1, 3, 128).ok_or(-22)?;
        io.write_vram(runlist, group[0])?;
        io.write_vram(runlist + 4, group[1])?;
        flush(io)?;
        invalidate_context_table(io, root, false)?;
        let status = (state.old_control & !(0xf << 16)) | (id << 16);
        *self.copy = Some(state);
        let start = (|| {
            io.write_reg(SYS_FLUSH, (flush_iova >> 8) as u32)?;
            masked_write(io, super::PMC_ENABLE, 1 << 6, 1 << 6)?;
            wait_register(io, super::PMC_ENABLE, |value| value & (1 << 6) != 0)?;
            io.write_reg(control, status)?;
            publish(io, runlist, id, chid, instance)
        })();
        if start.is_err() {
            self.stop_copy(io)?;
        }
        start
    }

    /// Stage a copy followed by the caller's non-stalling FIFO notification.
    /// The worker serializes CE0 copies and retains the ranges until completion.
    pub fn stage_copy(
        &mut self,
        io: &mut impl Io,
        source: u64,
        destination: u64,
        bytes: u32,
        notify: [u32; 7],
    ) -> Result<(u64, u32), i32> {
        if bytes == 0 || (source | destination | u64::from(bytes)) & 3 != 0 {
            return Err(-22);
        }
        let copy = self.copy.as_mut().ok_or(-19)?;
        let methods = |offset, count| ce::method_inc(ce::SUBCH_CE, offset, count);
        let packet = [
            methods(ce::METHOD_SET_OBJECT, 1),
            0xc0b5,
            methods(ce::METHOD_OFFSET_IN_UPPER, 4),
            (source >> 32) as u32,
            source as u32,
            (destination >> 32) as u32,
            destination as u32,
            methods(ce::METHOD_LINE_LENGTH_IN, 1),
            bytes,
            methods(ce::METHOD_SET_SEMAPHORE_A, 3),
            (DONE_VA >> 32) as u32,
            DONE_VA as u32,
            MARKER,
            methods(ce::METHOD_LAUNCH_DMA, 1),
            ce::LAUNCH_DMA_TRANSFER_NON_PIPELINED
                | ce::LAUNCH_DMA_SRC_PITCH
                | ce::LAUNCH_DMA_DST_PITCH
                | ce::LAUNCH_DMA_FLUSH_ENABLE
                | (1 << 3),
        ];
        io.write_vram(copy.done, 0)?;
        for (index, word) in packet.into_iter().chain(notify).enumerate() {
            io.write_vram(copy.push + 4 * index as u64, word)?;
        }
        let entry = ce::encode_gpfifo_entry_user(PUSH_VA, (packet.len() + notify.len()) as u32);
        let slot = copy.ring + u64::from(copy.put) * 8;
        io.write_vram(slot, entry[0])?;
        io.write_vram(slot + 4, entry[1])?;
        flush(io)?;
        copy.put = (copy.put + 1) % RING_ENTRIES;
        Ok((USERD_VA + u64::from(copy.chid) * 0x200 + 0x8c, copy.put))
    }

    pub fn check_copy(&self, io: &mut impl Io) -> Result<(), i32> {
        let copy = self.copy.as_ref().ok_or(-19)?;
        if io.read_vram(copy.done)? != MARKER {
            return Err(-5);
        }
        self.check_power(io)
    }

    pub fn report_copy(&self, io: &mut impl Io) -> Result<(), i32> {
        let copy = self.copy.as_ref().ok_or(-19)?;
        for register in [0x104, 0x2100, 0x252c, 0x259c, 0x104018] {
            let status = io.read_reg(register)?;
            io.note(register, status);
        }
        let get = io.read_vram(self.layout.userd + u64::from(copy.chid) * 0x200 + 0x88)?;
        let marker = io.read_vram(copy.done)?;
        io.note(0x88, get);
        io.note(0xc0b5, marker);
        Ok(())
    }

    pub fn stop_copy(&mut self, io: &mut impl Io) -> Result<(), i32> {
        stop(io, self.copy)
    }
}
