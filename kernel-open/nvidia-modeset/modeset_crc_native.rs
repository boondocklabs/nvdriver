// SPDX-License-Identifier: MIT

//! Core update completion and one-shot display CRC capture for C3 through C7.
//! The per-device commit mutex owns the pushbuffer and notifier state.

use super::{
    crc, session::NOTIFIER_CONTEXT, Display, Stream, CORE_HEAD_BASE, CORE_UPDATE, EBUSY, EOPNOTSUPP,
};
use core::sync::atomic::Ordering;
use kernel::bindings;

const TIMEOUT: i32 = -(bindings::ETIMEDOUT as i32);
const NO_DEVICE: i32 = -(bindings::ENODEV as i32);
const WAIT_NS: i64 = 3_000_000_000;

fn now() -> i64 {
    // SAFETY: The monotonic clock is available throughout device lifetime.
    unsafe { bindings::ktime_get() }
}

fn wait(word: *const u32, limit: i64, done: fn(u32) -> bool) -> bool {
    let deadline = limit.min(now().saturating_add(WAIT_NS));
    loop {
        // SAFETY: This word belongs to a live coherent DMA allocation. The
        // hardware publishes the completion word after the payload.
        if done(u32::from_le(unsafe { word.read_volatile() })) {
            // SAFETY: Order later payload reads after observing completion.
            unsafe { bindings::dma_rmb() };
            return true;
        }
        if now() >= deadline {
            return false;
        }
        // SAFETY: Only the per-device commit mutex is needed across this wait.
        unsafe { bindings::usleep_range_state(1000, 2000, bindings::TASK_UNINTERRUPTIBLE) };
    }
}

// A drained ring means that the engine consumed the methods. Only FINISHED
// confirms the update latched. Reserve 56 bytes before entering.
fn update(display: &Display, stream: &mut Stream<'_>, limit: i64) -> bool {
    let slot = display.notify_slot.load(Ordering::Relaxed);
    // SAFETY: The bound 4096-byte notifier has 256 aligned 16-byte slots.
    let word = unsafe {
        display
            .core_notifier
            .cpu
            .cast::<u32>()
            .add(slot as usize * 4)
    };
    // SAFETY: This slot is not the target of the previous timed-out update.
    unsafe {
        word.write_volatile(0);
        bindings::dma_wmb();
    }
    stream.emit(&[
        (0x0208, NOTIFIER_CONTEXT),
        (0x020c, (1 << 12) | (slot << 4)),
        (0x0218, 0),
        (0x021c, 0),
        (CORE_UPDATE, 1),
    ]);
    stream.kickoff();
    let finished = wait(word, limit, |status| status >> 30 == 2);
    if !finished {
        // A late write from this update must not acknowledge the next one.
        display
            .notify_slot
            .store((slot + 1) & 255, Ordering::Relaxed);
    }
    // Restore the null notifier even on timeout (HW bug 1945716).
    stream.emit(&[(0x0208, 0), (0x020c, 0)]);
    stream.kickoff();
    finished
}

fn supported(display: &Display) -> bool {
    display.caps.core_channel_class < 0xc97d
        && display.notify_bound
        && !display.core_notifier.cpu.is_null()
        && display.core_notifier.size >= 4096
}

pub(super) fn detach(display: &Display, stream: &mut Stream<'_>, head: u32) -> Result<(), i32> {
    if supported(display) {
        if !update(display, stream, now().saturating_add(WAIT_NS)) {
            return Err(TIMEOUT);
        }
        display
            .crc_pending
            .fetch_and(!(1 << head), Ordering::Relaxed);
    } else {
        stream.emit(&[(CORE_UPDATE, 0)]);
        stream.kickoff();
        if !super::wait_idle(stream.control, *stream.put) {
            return Err(EBUSY);
        }
    }
    Ok(())
}

fn stop(display: &Display, stream: &mut Stream<'_>, base: u32, limit: i64) -> bool {
    stream.emit(&[
        (base + crc::SET_CRC_CONTROL, 0),
        (base + crc::SET_CONTEXT_DMA_CRC, 0),
    ]);
    update(display, stream, limit)
}

pub(super) fn capture(
    display: &Display,
    head: u32,
    sor: u32,
    dp: bool,
) -> Result<crc::FrameCrc, i32> {
    if display.caps.core_channel_class >= 0xc97d {
        return Err(EOPNOTSUPP);
    }
    let index = head as usize;
    let context = display.crc_context(index).ok_or(NO_DEVICE)?;
    let buffer = display.crc_buffer(index).ok_or(NO_DEVICE)?;
    if !supported(display)
        || display.core_pb.cpu.is_null()
        || buffer.cpu.is_null()
        || buffer.size < (crc::NOTIFIER_WORDS * 4) as u64
    {
        return Err(NO_DEVICE);
    }
    let limit = now().saturating_add(3 * WAIT_NS);
    let mut stream = Stream {
        control: display.bar,
        buffer: &display.core_pb,
        // SAFETY: The caller holds the per-device commit mutex and a live
        // reference. No producer can change PUT until capture returns.
        put: unsafe { &mut *display.core_put.get() },
    };
    // Worst case is a pending stop, a start, then a mandatory stop.
    if !stream.reserve(3 * 72) {
        return Err(EBUSY);
    }
    let base = CORE_HEAD_BASE + head * 0x400;
    let bit = 1 << head;
    if display.crc_pending.load(Ordering::Relaxed) & bit != 0 {
        if !stop(display, &mut stream, base, limit) {
            return Err(TIMEOUT);
        }
        display.crc_pending.fetch_and(!bit, Ordering::Relaxed);
    }
    // SAFETY: The preceding capture was confirmed stopped. The buffer is
    // coherent and retained by this display for the entire query.
    unsafe {
        buffer.cpu.cast::<u8>().write_bytes(0, buffer.size as usize);
        bindings::dma_wmb();
    }
    stream.emit(&[
        (base + crc::SET_CONTEXT_DMA_CRC, context),
        (
            base + crc::SET_CRC_CONTROL,
            crc::control(if dp { 8 } else { 1 }, sor, head),
        ),
    ]);
    let started = update(display, &mut stream, limit);
    // Even an unconfirmed start can write one record on every vblank.
    if !stop(display, &mut stream, base, limit) {
        display.crc_pending.fetch_or(bit, Ordering::Relaxed);
        return Err(TIMEOUT);
    }
    if !started || !wait(buffer.cpu.cast(), limit, |status| status & 1 != 0) {
        return Err(TIMEOUT);
    }
    display.crc_sample(index).ok_or(-(bindings::EAGAIN as i32))
}
