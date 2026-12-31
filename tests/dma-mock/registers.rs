// SPDX-License-Identifier: MIT

//! Simulated MMIO for the BAR2, fault-buffer, TLB and VRAM host tests.

use core::{ffi::c_void, slice};
use std::sync::{LazyLock, Mutex};

#[path = "gp104.rs"]
mod gp104;
#[path = "vram_model.rs"]
mod vram_model;
use vram_model::Vram;

const IO: i32 = -5;
const INVALID: i32 = -22;
const PERMISSION: i32 = -1;
const NO_DEVICE: i32 = -19;

unsafe extern "C" {
    fn fixture_pci_is_removed(pci: *const c_void) -> bool;
    fn fixture_full_barriers() -> u32;
    fn fixture_dma_set_allocation_guard(required: bool, held: bool);
}

#[derive(Default)]
struct FaultSize {
    enabled: bool,
    held: bool,
    value: u32,
    capacity: u32,
    writes: u32,
    fail_at: u32,
}

#[derive(Default)]
struct Bind {
    enabled: bool,
    fail_write: bool,
    word: u32,
    states: [u32; 8],
    count: usize,
    cursor: usize,
    reads: u32,
    fence: u32,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum TlbStage {
    #[default]
    Initial,
    LowWritten,
    HighWritten,
    CommandWritten,
}

#[derive(Default)]
struct Tlb {
    enabled: bool,
    fail: bool,
    busy: bool,
    stage: TlbStage,
    flushes: u32,
    low: u32,
    high: u32,
    command: u32,
    ack: u32,
}

/// Register bank for the devinit runtime tests. Setup writes do not count
/// as hardware writes, and both injected read failures remain active.
#[derive(Default)]
struct Devinit {
    fail_nth: Option<(u64, u32)>,
    changes: [Option<(u64, u32, u32)>; 2],
    seen: [u32; 2],
    halt: Option<(u64, u32)>,
    fail_written: Option<(u64, bool)>,
    values: std::collections::BTreeMap<u64, u32>,
    failures: [Option<u64>; 2],
    writes: u32,
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_enable() {
    REGISTERS.lock().unwrap().devinit = Some(Devinit::default());
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_disable() {
    REGISTERS.lock().unwrap().devinit = None;
}

fn with_devinit<T>(f: impl FnOnce(&mut Devinit) -> T) -> T {
    let mut regs = REGISTERS.lock().unwrap();
    f(regs.devinit.as_mut().expect("MMIO fixture not enabled"))
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_set(offset: u64, value: u32) {
    with_devinit(|d| d.values.insert(offset, value));
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_fail_read(offset: u64) {
    with_devinit(|d| d.failures[0] = Some(offset));
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_fail_read_again(offset: u64) {
    with_devinit(|d| d.failures[1] = Some(offset));
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_writes() -> u32 {
    with_devinit(|d| d.writes)
}

// Host equivalent of the PCI owner's diagnostic sink.
#[unsafe(no_mangle)]
extern "C" fn nv_rs_xid_like_log(
    _: *mut c_void,
    kind: u32,
    a: u32,
    b: u32,
    c: u32,
    d: u32,
    e: u32,
    f: u32,
) {
    eprintln!("Xid kind {kind}: {a:x} {b:x} {c:x} {d:x} {e:x} {f:x}");
}

#[derive(Default)]
struct Prom {
    bytes: Vec<u8>,
    reads: u32,
    max_read: usize,
    glitch: Option<(usize, u32)>,
}

impl Prom {
    fn read(&mut self, offset: u64) -> Option<u32> {
        let at = usize::try_from(offset.checked_sub(0x30_0000)?).ok()?;
        // Count probes past the image as long as they target the PROM aperture.
        if at < 0x10_0000 {
            self.reads = self.reads.wrapping_add(1);
            self.max_read = self.max_read.max(at);
        }
        let mut value = u32::from_le_bytes(*self.bytes.get(at..)?.first_chunk()?);
        if let Some((_, bits)) = self.glitch.take_if(|(target, _)| *target == at) {
            value ^= bits;
        }
        Some(value)
    }
}

#[derive(Default)]
struct Registers {
    prom: Prom,
    devinit: Option<Devinit>,
    gp104: Option<gp104::Gp104>,
    calls: u32,
    value: u32,
    fault_size: FaultSize,
    bind: Bind,
    tlb: Tlb,
    vram: Vram,
}

static REGISTERS: LazyLock<Mutex<Registers>> = LazyLock::new(|| Mutex::new(Registers::default()));

impl Registers {
    fn read(&mut self, offset: u64) -> Result<u32, i32> {
        if let Some(d) = &mut self.devinit {
            if d.fail_written == Some((offset, true)) {
                d.fail_written = None;
                return Err(IO);
            }
            for (i, change) in d.changes.iter_mut().enumerate() {
                if let Some((addr, n, value)) = *change {
                    if addr == offset {
                        d.seen[i] += 1;
                        if d.seen[i] >= n {
                            d.values.insert(offset, value);
                            *change = None;
                        }
                    }
                }
            }
            if let Some((addr, n)) = d.fail_nth {
                if addr == offset {
                    if n == 1 {
                        d.fail_nth = None;
                        return Err(IO);
                    }
                    d.fail_nth = Some((addr, n.saturating_sub(1)));
                }
            }
            // BAR0 errors take precedence over the PROM backing bytes.
            if d.failures.contains(&Some(offset)) {
                return Err(IO);
            }
            // Explicit MMIO overrides shadow ROM, including glitch injection.
            if let Some(&value) = d.values.get(&offset) {
                return Ok(value);
            }
            return Ok(self.prom.read(offset).unwrap_or(0));
        }
        if let Some(gpu) = &mut self.gp104 {
            return gpu.read(offset);
        }
        if self.vram.enabled {
            assert!(self.fault_size.held);
            return self.vram.read(offset);
        }
        match offset {
            0x100e34 if self.fault_size.enabled => {
                if !self.fault_size.held {
                    return Err(PERMISSION);
                }
                Ok(self.fault_size.value)
            }
            0x1710 if self.bind.enabled => {
                if !self.fault_size.held || unsafe { fixture_full_barriers() } <= self.bind.fence {
                    return Err(PERMISSION);
                }
                self.bind.reads = self.bind.reads.wrapping_add(1);
                let value = self.bind.states[self.bind.cursor];
                if self.bind.cursor + 1 < self.bind.count {
                    self.bind.cursor += 1;
                }
                Ok(value)
            }
            0x100c80 | 0x70000 if self.tlb.enabled => {
                if !self.fault_size.held {
                    return Err(PERMISSION);
                }
                if offset == 0x100c80 {
                    match self.tlb.stage {
                        TlbStage::Initial => Ok(0x10000),
                        TlbStage::CommandWritten => Ok(self.tlb.ack),
                        _ => panic!("TLB status read before command"),
                    }
                } else {
                    assert!(self.tlb.flushes > 0);
                    Ok(if self.tlb.busy { 3 } else { 0 })
                }
            }
            0x50 => Ok(self.value),
            _ => Err(INVALID),
        }
    }

    fn write(&mut self, offset: u64, value: u32) -> Result<(), i32> {
        if let Some(d) = &mut self.devinit {
            if d.writes >= 512 {
                return Err(-28);
            }
            d.writes += 1;
            let mask = d.halt.filter(|h| h.0 == offset).map_or(0, |h| h.1);
            if d.fail_written == Some((offset, false)) {
                d.fail_written = Some((offset, true));
            }
            d.values.insert(offset, value | mask);
            return Ok(());
        }
        if let Some(gpu) = &mut self.gp104 {
            return gpu.write(offset, value);
        }
        if self.vram.enabled {
            assert!(self.fault_size.held);
            return self.vram.write(offset, value);
        }
        match offset {
            0x100e34 if self.fault_size.enabled => {
                if !self.fault_size.held {
                    return Err(PERMISSION);
                }
                self.fault_size.writes = self.fault_size.writes.wrapping_add(1);
                if self.fault_size.writes == self.fault_size.fail_at {
                    return Err(IO);
                }
                self.fault_size.value = if value & 0x40000000 != 0 {
                    (value & 0xfff00000) | self.fault_size.capacity
                } else {
                    value
                };
            }
            0x1714 if self.bind.enabled => {
                if !self.fault_size.held {
                    return Err(PERMISSION);
                }
                self.bind.fence = unsafe { fixture_full_barriers() };
                if self.bind.fail_write {
                    return Err(IO);
                }
                self.bind.word = value;
            }
            0x100cb8 | 0x100cec | 0x100cbc | 0x70000 if self.tlb.enabled => {
                if !self.fault_size.held {
                    return Err(PERMISSION);
                }
                match offset {
                    0x100cb8 => {
                        assert!(self.tlb.stage == TlbStage::Initial);
                        self.tlb.low = value;
                        self.tlb.stage = TlbStage::LowWritten;
                    }
                    0x100cec => {
                        assert!(self.tlb.stage == TlbStage::LowWritten);
                        self.tlb.high = value;
                        self.tlb.stage = TlbStage::HighWritten;
                    }
                    0x100cbc => {
                        assert!(self.tlb.stage == TlbStage::HighWritten);
                        self.tlb.command = value;
                        self.tlb.stage = TlbStage::CommandWritten;
                        if self.tlb.fail {
                            return Err(IO);
                        }
                    }
                    _ => {
                        assert!(self.tlb.stage == TlbStage::CommandWritten);
                        assert_eq!(value, 1);
                        self.tlb.flushes = self.tlb.flushes.wrapping_add(1);
                    }
                }
            }
            0x50 => self.value = value,
            _ => return Err(INVALID),
        }
        Ok(())
    }
}

#[cfg_attr(
    nv_rs_mock_read_override,
    unsafe(export_name = "fixture_base_pci_read32")
)]
#[cfg_attr(not(nv_rs_mock_read_override), unsafe(no_mangle))]
unsafe extern "C" fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    let mut regs = REGISTERS.lock().unwrap();
    regs.calls = regs.calls.wrapping_add(1);
    if unsafe { fixture_pci_is_removed(pci) } {
        return NO_DEVICE;
    }
    let register = if offset == 0x88004 {
        unsafe { super::pci::command(pci) }
    } else {
        regs.read(offset)
    };
    match register {
        Ok(word) => {
            unsafe { value.write(word) };
            0
        }
        Err(error) => error,
    }
}

#[cfg_attr(
    nv_rs_mock_write_override,
    unsafe(export_name = "fixture_base_pci_write32")
)]
#[cfg_attr(not(nv_rs_mock_write_override), unsafe(no_mangle))]
unsafe extern "C" fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32 {
    let mut regs = REGISTERS.lock().unwrap();
    regs.calls = regs.calls.wrapping_add(1);
    if unsafe { fixture_pci_is_removed(pci) } {
        return NO_DEVICE;
    }
    regs.write(offset, value).err().unwrap_or(0)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_register_reset() {
    let mut regs = REGISTERS.lock().unwrap();
    regs.calls = 0;
    regs.value = 0;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_register_accesses() -> u32 {
    REGISTERS.lock().unwrap().calls
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_size_config(value: u32, capacity: u32, fail_at: u32) {
    let mut regs = REGISTERS.lock().unwrap();
    regs.fault_size = FaultSize {
        enabled: true,
        value,
        capacity,
        fail_at,
        ..Default::default()
    };
    unsafe { fixture_dma_set_allocation_guard(true, false) };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_size_lock() -> i32 {
    let mut regs = REGISTERS.lock().unwrap();
    if regs.fault_size.held {
        return -16;
    }
    regs.fault_size.held = true;
    unsafe { fixture_dma_set_allocation_guard(regs.fault_size.enabled, true) };
    0
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_size_unlock() {
    let mut regs = REGISTERS.lock().unwrap();
    assert!(regs.fault_size.held);
    regs.fault_size.held = false;
    unsafe { fixture_dma_set_allocation_guard(regs.fault_size.enabled, false) };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_size_issued() -> u32 {
    REGISTERS.lock().unwrap().fault_size.writes
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_size_locked() -> bool {
    REGISTERS.lock().unwrap().fault_size.held
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_size_disable() {
    let mut regs = REGISTERS.lock().unwrap();
    assert!(!regs.fault_size.held);
    regs.fault_size.enabled = false;
    unsafe { fixture_dma_set_allocation_guard(false, false) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_bind_config(states: *const u32, count: u32, fail_write: bool) {
    let count = count as usize;
    assert!((1..=8).contains(&count));
    let mut bind = Bind {
        enabled: true,
        fail_write,
        count,
        fence: unsafe { fixture_full_barriers() },
        ..Default::default()
    };
    bind.states[..count].copy_from_slice(unsafe { slice::from_raw_parts(states, count) });
    REGISTERS.lock().unwrap().bind = bind;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_bind_last_word() -> u32 {
    REGISTERS.lock().unwrap().bind.word
}

#[unsafe(no_mangle)]
extern "C" fn fixture_bind_status_reads() -> u32 {
    REGISTERS.lock().unwrap().bind.reads
}

#[unsafe(no_mangle)]
extern "C" fn fixture_bind_disable() {
    let mut regs = REGISTERS.lock().unwrap();
    assert!(!regs.fault_size.held);
    regs.bind.enabled = false;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_config(fail: bool, busy: bool) {
    REGISTERS.lock().unwrap().tlb = Tlb {
        enabled: true,
        fail,
        busy,
        ack: 0x8000,
        ..Default::default()
    };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_set_ack(ack: u32) {
    REGISTERS.lock().unwrap().tlb.ack = ack;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_write32_unless_suspend_revoked(
    pci: *mut c_void,
    offset: u64,
    value: u32,
) -> i32 {
    // SAFETY: the caller provides the PCI fixture and no callback.
    unsafe {
        nv_rs_pci_write32_after_unless_suspend_revoked(pci, offset, value, None, core::ptr::null_mut())
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_write32_after_unless_suspend_revoked(
    pci: *mut c_void,
    offset: u64,
    value: u32,
    before_write: Option<unsafe extern "C" fn(*mut c_void)>,
    context: *mut c_void,
) -> i32 {
    if pci.is_null() || offset & 3 != 0 {
        return INVALID;
    }
    // SAFETY: pci is the caller's retained fixture.
    if unsafe { fixture_pci_is_removed(pci) } {
        return NO_DEVICE;
    }
    if super::pci::nv_rs_pci_is_suspend_dma_revoked(pci) {
        return IO;
    }
    {
        let regs = REGISTERS.lock().unwrap();
        let valid = regs.devinit.is_some()
            || regs.gp104.is_some()
            || regs.vram.enabled
            || (regs.fault_size.enabled && offset == 0x100e34)
            || (regs.bind.enabled && offset == 0x1714)
            || (regs.tlb.enabled && matches!(offset, 0x100cb8 | 0x100cec | 0x100cbc | 0x70000))
            || offset == 0x50;
        if !valid {
            return INVALID;
        }
    }
    if let Some(publish) = before_write {
        // SAFETY: the fixture keeps the supplied context live through the write.
        unsafe { publish(context) };
    }
    // SAFETY: the caller retains pci through the register access.
    unsafe { nv_rs_pci_write32(pci, offset, value) }
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_disable() {
    let mut regs = REGISTERS.lock().unwrap();
    assert!(!regs.fault_size.held);
    regs.tlb.enabled = false;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_flush_count() -> u32 {
    REGISTERS.lock().unwrap().tlb.flushes
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_target_low() -> u32 {
    REGISTERS.lock().unwrap().tlb.low
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_target_high() -> u32 {
    REGISTERS.lock().unwrap().tlb.high
}

#[unsafe(no_mangle)]
extern "C" fn fixture_tlb_trigger() -> u32 {
    REGISTERS.lock().unwrap().tlb.command
}

#[unsafe(no_mangle)]
extern "C" fn fixture_vram_enable(scrub: bool) {
    REGISTERS.lock().unwrap().vram.enable(scrub);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_vram_disable() {
    REGISTERS.lock().unwrap().vram.enabled = false;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_vram_fail(n: u32) {
    REGISTERS.lock().unwrap().vram.fail_after(n);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_vram_window_value() -> u32 {
    REGISTERS.lock().unwrap().vram.window
}

#[unsafe(no_mangle)]
extern "C" fn fixture_vram_word(physical: u64) -> u32 {
    REGISTERS.lock().unwrap().vram.word(physical)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_get(off: u64) -> u32 {
    with_devinit(|d| d.values.get(&off).copied().unwrap_or(0))
}
#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_fail_read_nth(off: u64, n: u32) {
    with_devinit(|d| d.fail_nth = Some((off, n)))
}
#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_after_reads(off: u64, n: u32, v: u32) {
    with_devinit(|d| {
        d.changes[0] = Some((off, n, v));
        d.seen[0] = 0;
    })
}
#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_after_reads_second(off: u64, n: u32, v: u32) {
    with_devinit(|d| {
        d.changes[1] = Some((off, n, v));
        d.seen[1] = 0;
    })
}
#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_after_reads_seen_count() -> u32 {
    with_devinit(|d| d.seen[0])
}
#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_halt_on_write(off: u64, mask: u32) {
    with_devinit(|d| d.halt = Some((off, mask)))
}
#[unsafe(no_mangle)]
extern "C" fn fixture_mmio_fail_after_write(off: u64) {
    with_devinit(|d| d.fail_written = Some((off, false)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_prom_set(data: *const u8, len: usize) {
    let bytes = if data.is_null() {
        Vec::new()
    } else {
        // SAFETY: The fixture caller provides len readable bytes for this copy.
        unsafe { slice::from_raw_parts(data, len) }.to_vec()
    };
    REGISTERS.lock().unwrap().prom = Prom {
        bytes,
        ..Prom::default()
    };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_prom_glitch_once(offset: usize, bits: u32) {
    REGISTERS.lock().unwrap().prom.glitch = (bits != 0).then_some((offset, bits));
}

#[unsafe(no_mangle)]
extern "C" fn fixture_prom_reads() -> u32 {
    REGISTERS.lock().unwrap().prom.reads
}

#[unsafe(no_mangle)]
extern "C" fn fixture_prom_max_read() -> usize {
    REGISTERS.lock().unwrap().prom.max_read
}
