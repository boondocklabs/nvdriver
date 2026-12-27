// SPDX-License-Identifier: MIT

//! Coherent DMA round-trip and interrupt state checks on the QEMU EDU device.

use core::{
    ffi::c_void,
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
use kernel::{bindings as b, types::Opaque};

use super::{
    nv_rs_dma_allocate, nv_rs_dma_context_close, nv_rs_dma_context_create, nv_rs_dma_context_live,
    nv_rs_dma_cpu_ptr, nv_rs_dma_map, nv_rs_dma_read, nv_rs_dma_release, nv_rs_dma_sync_cpu,
    nv_rs_dma_sync_device, nv_rs_dma_unmap, nv_rs_dma_write, Backing, Mapping,
};

const MSI: u32 = 2;
const INTX: u32 = 4;
const NONE: u32 = 0;
const HANDLED: u32 = 1;
const EIO: i32 = -(b::EIO as i32);
const EBUSY: i32 = -(b::EBUSY as i32);
const HZ: usize = b::CONFIG_HZ as usize;

#[repr(C)]
struct Ops {
    mask: unsafe extern "C" fn(*mut c_void) -> i32,
    unmask: unsafe extern "C" fn(*mut c_void) -> i32,
    top: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    thread: unsafe extern "C" fn(*mut c_void, u32),
}

#[repr(C)]
struct ThreadContext {
    thread_id: u64,
    cpu: u32,
    in_interrupt: u32,
}

#[repr(C)]
pub(super) struct Report {
    pub(super) checks: u32,
    pub(super) mode: u32,
    pub(super) host_irq_checks: u32,
    pub(super) dma_poll_reads: u32,
}

unsafe extern "C" {
    fn nv_rs_pci_bus_master(pci: *mut c_void, enabled: bool) -> i32;
    fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_read32_irq(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_write32_irq(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_thread_current(out: *mut ThreadContext) -> i32;
    fn vm_edu_irq_allowed() -> u32;
    fn vm_edu_hardirq_context_matches() -> bool;
    fn vm_host_irq_services() -> i32;
    fn nv_rs_irq_prepare_cold_pci(
        pci: *mut c_void,
        msi_config: u32,
        admitted: u32,
        capable: bool,
        legacy: bool,
        ops: *const Ops,
        context: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn nv_rs_irq_vectors(owner: *const c_void) -> u32;
    fn nv_rs_irq_mode(owner: *const c_void) -> u32;
    fn nv_rs_irq_arm(owner: *mut c_void) -> i32;
    fn nv_rs_irq_quiesce(owner: *mut c_void) -> i32;
    fn nv_rs_irq_close(owner: *mut c_void) -> i32;
}

struct Guest {
    pci: *mut c_void,
    done: Opaque<b::completion>,
    producer_enabled: AtomicBool,
    fail_mask: AtomicBool,
    fail_unmask: AtomicBool,
    irq_thread_context_valid: AtomicBool,
    host_irq_checks: AtomicU32,
}

unsafe extern "C" fn mask(context: *mut c_void) -> i32 {
    let guest = unsafe { &*context.cast::<Guest>() };
    if guest.fail_mask.load(Ordering::Relaxed) {
        return EIO;
    }
    let mut busy = 0;
    let status = unsafe { nv_rs_pci_read32(guest.pci, 0x98, &mut busy) };
    if status != 0 {
        return status;
    }
    if busy & 1 != 0 {
        return EBUSY;
    }
    guest.producer_enabled.store(false, Ordering::Relaxed);
    let mut pending = 0;
    let status = unsafe { nv_rs_pci_read32(guest.pci, 0x24, &mut pending) };
    if status != 0 {
        return status;
    }
    unsafe { nv_rs_pci_write32(guest.pci, 0x64, pending) }
}

unsafe extern "C" fn unmask(context: *mut c_void) -> i32 {
    let guest = unsafe { &*context.cast::<Guest>() };
    guest.producer_enabled.store(true, Ordering::Relaxed);
    if guest.fail_unmask.load(Ordering::Relaxed) {
        -(b::EAGAIN as i32)
    } else {
        0
    }
}

unsafe extern "C" fn top(context: *mut c_void, vector: u32) -> u32 {
    let guest = unsafe { &*context.cast::<Guest>() };
    let mut pending = 0;
    unsafe {
        if vector != 0 || nv_rs_pci_read32_irq(guest.pci, 0x24, &mut pending) != 0 || pending == 0 {
            return NONE;
        }
        if nv_rs_pci_write32_irq(guest.pci, 0x64, pending) != 0 {
            return NONE;
        }

        let mut snapshot = MaybeUninit::<ThreadContext>::uninit();
        let valid = nv_rs_thread_current(snapshot.as_mut_ptr()) == 0 && {
            let snapshot = snapshot.assume_init_ref();
            snapshot.thread_id == 0 && snapshot.in_interrupt == 1
        };
        guest
            .irq_thread_context_valid
            .store(valid, Ordering::Relaxed);
        assert!(
            vm_edu_hardirq_context_matches() && vm_host_irq_services() == 4,
            "NV_RS_VM_FAIL host OS IRQ services"
        );
        guest.host_irq_checks.fetch_add(4, Ordering::Relaxed);
        b::complete(guest.done.get());
    }
    HANDLED
}

unsafe extern "C" fn thread(_: *mut c_void, _: u32) {}

static OPS: Ops = Ops {
    mask,
    unmask,
    top,
    thread,
};

macro_rules! check {
    ($count:ident, $condition:expr) => {{
        assert!($condition);
        $count += 1;
    }};
}

fn ticks() -> usize {
    unsafe { ptr::read_volatile(&raw const b::jiffies) }
}

// All previous IRQ completions have been consumed before starting a new DMA.
unsafe fn transfer(
    guest: &Guest,
    source: u64,
    destination: u64,
    bytes: u32,
    command: u32,
    report: &mut Report,
) -> u32 {
    let mut checks = 0;
    let deadline = ticks().wrapping_add(3 * HZ);
    check!(checks, guest.producer_enabled.load(Ordering::Relaxed));

    unsafe {
        // Matches Linux reinit_completion(), which does not replace the waitqueue.
        (&raw mut (*guest.done.get()).done).write_volatile(0);
        for (offset, value) in [
            (0x80, source as u32),
            (0x84, (source >> 32) as u32),
            (0x88, destination as u32),
            (0x8c, (destination >> 32) as u32),
            (0x90, bytes),
            (0x94, 0),
            (0x98, command | 4),
        ] {
            check!(checks, nv_rs_pci_write32(guest.pci, offset, value) == 0);
        }

        let mut busy = 0;
        loop {
            assert_eq!(
                nv_rs_pci_read32(guest.pci, 0x98, &mut busy),
                0,
                "NV_RS_VM_FAIL DMA status read"
            );
            report.dma_poll_reads += 1;
            if busy & 1 == 0 {
                break;
            }
            b::msleep(5);
            if (ticks().wrapping_sub(deadline) as isize) >= 0 {
                break;
            }
        }
        // Every poll checked the return code. Report it once per transfer.
        checks += 1;
        check!(checks, busy & 1 == 0);
        check!(
            checks,
            b::wait_for_completion_timeout(guest.done.get(), HZ) != 0
        );
    }
    checks
}

#[no_mangle]
pub(super) unsafe extern "C" fn vm_edu_dma_irq_checks(pci: *mut c_void, out: *mut Report) {
    let mut checks = 0;
    let mut report = Report {
        checks: 0,
        host_irq_checks: 0,
        dma_poll_reads: 0,
        mode: 0,
    };
    let guest = Guest {
        pci,
        done: Opaque::uninit(),
        producer_enabled: AtomicBool::new(false),
        fail_mask: AtomicBool::new(false),
        fail_unmask: AtomicBool::new(false),
        irq_thread_context_valid: AtomicBool::new(false),
        host_irq_checks: AtomicU32::new(0),
    };
    let mut dma = ptr::null_mut();
    let mut backing = MaybeUninit::<Backing>::uninit();
    let mut mapping = MaybeUninit::<Mapping>::uninit();
    const BYTES: u64 = 64;

    unsafe {
        b::init_completion(guest.done.get());
        check!(checks, nv_rs_dma_context_create(pci, 32, &mut dma) == 0);
        check!(
            checks,
            nv_rs_dma_allocate(dma, 4096, 4096, backing.as_mut_ptr()) == 0
        );
        let backing = backing.assume_init_ref();
        check!(
            checks,
            nv_rs_dma_map(dma, backing, mapping.as_mut_ptr()) == 0
        );
        let mapping = mapping.assume_init_ref();
        let mut duplicate = MaybeUninit::<Mapping>::uninit();
        check!(
            checks,
            nv_rs_dma_map(dma, backing, duplicate.as_mut_ptr()) == EBUSY
        );
        check!(checks, nv_rs_dma_release(dma, backing) == EBUSY);
        check!(
            checks,
            nv_rs_dma_context_close(dma) == EBUSY && nv_rs_dma_context_live(dma) == 1
        );
        let mut cpu = ptr::null_mut();
        let mut bytes = 0;
        check!(
            checks,
            nv_rs_dma_cpu_ptr(dma, backing, mapping, &mut cpu, &mut bytes) == 0
                && !cpu.is_null()
                && bytes == 4096
                && b::memchr_inv(cpu, 0, bytes as usize).is_null()
        );

        check!(checks, nv_rs_pci_bus_master(pci, true) == 0);
        let mut irq = ptr::null_mut();
        let allowed = vm_edu_irq_allowed();
        check!(
            checks,
            nv_rs_irq_prepare_cold_pci(
                pci,
                u32::from(allowed == MSI),
                0,
                allowed == MSI,
                allowed == INTX,
                &OPS,
                NonNull::from(&guest).as_ptr().cast(),
                &mut irq
            ) == 0
        );
        check!(checks, nv_rs_irq_vectors(irq) == 1);
        report.mode = nv_rs_irq_mode(irq);
        check!(checks, report.mode == allowed);

        // Failed rollback retains handlers disarmed. Re-arm after clearing both faults.
        guest.fail_unmask.store(true, Ordering::Relaxed);
        guest.fail_mask.store(true, Ordering::Relaxed);
        check!(checks, nv_rs_irq_arm(irq) == EIO);
        check!(checks, nv_rs_irq_close(irq) == EIO);
        guest.fail_unmask.store(false, Ordering::Relaxed);
        guest.fail_mask.store(false, Ordering::Relaxed);
        check!(checks, nv_rs_irq_arm(irq) == 0);

        let data = core::array::from_fn::<_, 64, _>(|index| (index as u8) ^ 0x5a);
        let mut result = [0u8; 64];
        check!(
            checks,
            nv_rs_dma_write(dma, backing, 0, data.as_ptr().cast(), BYTES) == 0
        );
        check!(
            checks,
            nv_rs_dma_sync_device(dma, backing, mapping, 0, BYTES) == 0
        );
        checks += transfer(
            &guest,
            mapping.address,
            0x40000,
            BYTES as u32,
            1,
            &mut report,
        );
        checks += transfer(
            &guest,
            0x40000,
            mapping.address + 128,
            BYTES as u32,
            3,
            &mut report,
        );
        check!(
            checks,
            nv_rs_dma_sync_cpu(dma, backing, mapping, 128, BYTES) == 0
        );
        check!(
            checks,
            nv_rs_dma_read(dma, backing, 128, result.as_mut_ptr().cast(), BYTES) == 0
        );
        check!(checks, result == data);

        check!(checks, nv_rs_irq_quiesce(irq) == 0);
        check!(checks, nv_rs_irq_arm(irq) == 0);
        check!(checks, nv_rs_irq_close(irq) == 0);
        check!(
            checks,
            guest.irq_thread_context_valid.load(Ordering::Relaxed)
        );
        report.host_irq_checks = guest.host_irq_checks.load(Ordering::Relaxed);
        check!(checks, nv_rs_pci_bus_master(pci, false) == 0);
        check!(checks, nv_rs_dma_unmap(dma, backing, mapping) == 0);
        check!(checks, nv_rs_dma_release(dma, backing) == 0);
        check!(checks, nv_rs_dma_context_close(dma) == 0);
        report.checks = checks;
        out.write(report);
    }
}
