// SPDX-License-Identifier: MIT

//! Check concurrent acquisition, removal and delayed GPU destruction on EDU.

use core::{
    ffi::c_void,
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::{
    bindings as b, error::from_err_ptr, sync::aref::AlwaysRefCounted, task::Task, types::Opaque,
};

use super::{
    nv_rs_gpu_owner_create, nv_rs_gpu_owner_pending, nv_rs_gpu_owner_queue_destroy,
    nv_rs_gpu_owner_queue_init, nv_rs_gpu_owner_register_open, nv_rs_gpu_owner_remove,
    nv_rs_gpu_owner_retries, nv_rs_gpu_owner_state, nv_rs_gpu_owner_waiters, nv_rs_pci_get,
    nv_rs_pci_pdev, nv_rs_pci_put, Key, Owner, ProbeInfo,
};

#[path = "edu_lifetime_report.rs"]
mod edu_lifetime_report;
use edu_lifetime_report::LifetimeReport;

const HZ: usize = b::CONFIG_HZ as usize;
const EEXIST: i32 = -(b::EEXIST as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ENOENT: i32 = -(b::ENOENT as i32);
const EBUSY: i32 = -(b::EBUSY as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);
const EWOULDBLOCK: i32 = -(b::EWOULDBLOCK as i32);

#[repr(C)]
struct SysmemConfig {
    root: u32,
    parent: u32,
    object: u32,
    dma_bits: u32,
    max_segment: u64,
    boundary_mask: u64,
    os_page: u64,
    gpu_page: u64,
    privilege: u32,
    cache_mode: u32,
    flags: u32,
    reserved: u32,
}

const _: () = assert!(size_of::<SysmemConfig>() == 64);

unsafe extern "C" {
    fn nv_rs_gpu_close(state: *mut c_void) -> i32;
    fn nv_rs_sysmem_state_size() -> usize;
    fn nv_rs_sysmem_state_align() -> usize;
    fn nv_rs_sysmem_prepare(
        pci: *mut c_void,
        state: *mut c_void,
        config: *const SysmemConfig,
        storage: *mut c_void,
        initialized: *mut u32,
    ) -> i32;
    fn nv_rs_sysmem_allocate(
        storage: *mut c_void,
        request: *mut c_void,
        request_size: usize,
        params: *mut c_void,
        params_size: usize,
    ) -> u32;
    fn nv_rs_sysmem_close(storage: *mut c_void) -> u32;
    fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn vm_edu_pci_domain(pdev: *mut b::pci_dev) -> u32;
    fn vm_edu_irq_allowed() -> u32;
    fn vm_pci_power_usage(pci: *mut c_void) -> i32;
    fn vm_gpu_lease_size() -> usize;
    fn vm_gpu_lease_acquire(state: *mut c_void, lease: *mut c_void) -> i32;
    fn vm_gpu_lease_ready(lease: *mut c_void) -> bool;
    fn vm_gpu_lease_drop(lease: *mut c_void);
    fn vm_gpu_registers_size() -> usize;
    fn vm_gpu_registers_acquire(lease: *mut c_void, registers: *mut c_void) -> i32;
    fn vm_gpu_registers_read(registers: *mut c_void, offset: u32, value: *mut u32) -> i32;
    fn vm_gpu_registers_write(registers: *mut c_void, offset: u32, value: u32) -> i32;
    fn vm_gpu_registers_drop(registers: *mut c_void);
    fn vm_gpu_locked_size() -> usize;
    fn vm_gpu_locked_acquire(lease: *mut c_void, locked: *mut c_void) -> i32;
    fn vm_gpu_locked_read(locked: *mut c_void, offset: u32, value: *mut u32) -> i32;
    fn vm_gpu_locked_write(locked: *mut c_void, offset: u32, value: u32) -> i32;
    fn vm_gpu_locked_drop(locked: *mut c_void);
    fn vm_cold_msi_config(locked: *mut c_void, msi: u32) -> i32;
    fn vm_gpu_waited_acquire(state: *mut c_void) -> i32;
    fn vm_gpu_fail_closes(count: u32);
    fn vm_nano_timer(lease: *mut c_void) -> i32;
    fn vm_nano_size() -> usize;
    fn vm_nano_hold(lease: *mut c_void, nano: *mut c_void) -> i32;
    fn vm_nano_removed(nano: *mut c_void) -> i32;
    fn vm_os_event(lease: *mut c_void) -> i32;
    fn vm_device_software(lease: *mut c_void, pci: *mut c_void) -> i32;
    fn vm_first_open_cpu_state(lease: *mut c_void) -> i32;
    fn vm_gpu_registry_probe(
        lease: *mut c_void,
        key: *mut Key,
        domain: u32,
        bus: u32,
        slot: u32,
        function: u32,
        base: u64,
        bytes: u64,
    ) -> i32;
    fn vm_gpu_registry_removed(key: *const Key) -> i32;
    fn vm_native_memory(lease: *mut c_void, pci: *mut c_void) -> i32;
    fn vm_nano_call_irqoff(
        context: *mut c_void,
        call: unsafe extern "C" fn(*mut c_void) -> i32,
    ) -> i32;
}

macro_rules! check {
    ($report:ident, $condition:expr) => {
        assert!($condition, "NV_RS_VM_FAIL {}", stringify!($condition));
        $report.checks += 1;
    };
    ($report:ident, $counter:ident, $condition:expr) => {
        check!($report, $condition);
        $report.$counter += 1;
    };
}

fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let ticks = || unsafe { ptr::read_volatile(&raw const b::jiffies) };
    let deadline = ticks().wrapping_add(HZ);
    while !condition() && (ticks().wrapping_sub(deadline) as isize) < 0 {
        unsafe { b::msleep(1) };
    }
    condition()
}

unsafe fn storage(size: usize) -> *mut c_void {
    unsafe { b::__kmalloc_noprof(size, b::GFP_KERNEL | b::__GFP_ZERO) }
}

struct Work {
    context: *mut c_void,
    done: Opaque<b::completion>,
    result: AtomicI32,
}

impl Work {
    fn new(context: *mut c_void) -> Self {
        Self {
            context,
            done: Opaque::uninit(),
            result: AtomicI32::new(999),
        }
    }

    unsafe fn start(
        &self,
        entry: unsafe extern "C" fn(*mut c_void) -> i32,
        name: &core::ffi::CStr,
    ) -> *mut b::task_struct {
        // The caller keeps this work at a stable address until stop has joined
        // the worker. Before wakeup, the freshly created task cannot exit.
        unsafe {
            b::init_completion(self.done.get());
            let task = b::kthread_create_on_node(
                Some(entry),
                NonNull::from(self).as_ptr().cast(),
                -1,
                name.as_ptr().cast(),
            );
            if from_err_ptr(task).is_ok_and(|task| !task.is_null()) {
                (&*task.cast::<Task>()).inc_ref();
                b::wake_up_process(task);
            }
            task
        }
    }
}

unsafe extern "C" fn acquire_thread(context: *mut c_void) -> i32 {
    let work = unsafe { &*context.cast::<Work>() };
    work.result.store(
        unsafe { vm_gpu_waited_acquire(work.context) },
        Ordering::Release,
    );
    unsafe { b::complete(work.done.get()) };
    0
}

unsafe extern "C" fn remove_thread(context: *mut c_void) -> i32 {
    let work = unsafe { &*context.cast::<Work>() };
    unsafe {
        nv_rs_gpu_owner_remove(work.context.cast());
        b::complete(work.done.get());
    }
    0
}

unsafe extern "C" fn try_locked_irqoff(context: *mut c_void) -> i32 {
    let [lease, rejected] = unsafe { *context.cast::<[*mut c_void; 2]>() };
    unsafe { vm_gpu_locked_acquire(lease, rejected) }
}

unsafe fn open_fixture_node(name: &[u8]) -> i32 {
    let file = unsafe { b::filp_open(name.as_ptr().cast(), b::O_RDONLY as i32, 0) };
    match from_err_ptr(file) {
        Ok(file) => {
            unsafe { b::filp_close(file, ptr::null_mut()) };
            0
        }
        Err(error) => error.to_errno(),
    }
}

unsafe fn open_checks(
    report: &mut LifetimeReport,
    pci: *mut c_void,
    pdev: *mut b::pci_dev,
    owner: *mut Owner,
    lease: *mut c_void,
    node: &mut [u8; 64],
) {
    // Match dev_name for the PCI device while this fixture keeps its lease.
    unsafe {
        check!(report, vm_first_open_cpu_state(lease) == 0);
        check!(report, nv_rs_gpu_owner_register_open(owner) == 0);
        let device = &(*pdev).dev;
        let name = if device.init_name.is_null() {
            device.kobj.name
        } else {
            device.init_name
        };
        b::scnprintf(
            node.as_mut_ptr().cast(),
            node.len(),
            c"/dev/nvidia-rs-%s".as_ptr().cast(),
            name,
        );
        let usage = vm_pci_power_usage(pci);
        let irq = (*pdev).irq;
        let line_action = b::irq_has_action(irq);
        for attempt in 0..2 {
            check!(report, open_fixture_node(node) == EOPNOTSUPP);
            check!(
                report,
                (*pdev).msi_enabled() == 0
                    && (*pdev).msix_enabled() == 0
                    && (*pdev).irq == irq
                    && b::irq_has_action(irq) == line_action
            );
            check!(report, vm_pci_power_usage(pci) == usage);
            if attempt == 0 {
                check!(report, vm_first_open_cpu_state(lease) == 1);
            }
        }
    }
}

#[no_mangle]
unsafe extern "C" fn vm_edu_gpu_lifetime(pci: *mut c_void, out: *mut LifetimeReport) {
    let mut stats = LifetimeReport::default();
    // Use a synthetic identity without starting hardware or publishing
    // readiness. The PCI lease and all ABI allocations stay live through
    // their explicit close calls, including when either worker is running.
    unsafe {
        let pdev = nv_rs_pci_pdev(pci).cast::<b::pci_dev>();
        let info = ProbeInfo {
            vendor: 0x10de,
            device: 0x1db5,
            subvendor: 0x10de,
            subdevice: 0,
            boot0: 0x140000a1,
            boot1: 0,
            boot42: 0x14000000,
        };
        let mut owner = ptr::null_mut();
        check!(stats, nv_rs_gpu_owner_queue_init() == 0);
        check!(stats, nv_rs_pci_get(pci));
        check!(stats, nv_rs_gpu_owner_create(pci, &info, &mut owner) == 0);
        check!(stats, nv_rs_gpu_owner_pending() == 1);
        let state = nv_rs_gpu_owner_state(owner);
        let size = vm_gpu_lease_size();
        check!(stats, size > 0 && size < 1024);
        let lease = storage(size);
        check!(stats, !lease.is_null());
        check!(stats, vm_gpu_lease_acquire(state, lease) == 0);
        check!(stats, !vm_gpu_lease_ready(lease));

        let mut key = MaybeUninit::<Key>::uninit();
        let bus = u32::from((*(*pdev).bus).number);
        let devfn = (*pdev).devfn;
        let bar = &(*pdev).resource[0];
        let registry = vm_gpu_registry_probe(
            lease,
            key.as_mut_ptr(),
            vm_edu_pci_domain(pdev),
            bus,
            devfn >> 3,
            devfn & 7,
            bar.start,
            bar.end - bar.start + 1,
        );
        check!(stats, registry == 14);
        stats.gpu_registry_checks = registry as u32;
        stats.native_memory_checks = vm_native_memory(lease, pci) as u32;
        check!(stats, stats.native_memory_checks == 24);

        check!(stats, nv_rs_pci_get(pci));
        let probe_retry_before = nv_rs_gpu_owner_retries();
        vm_gpu_fail_closes(1);
        let mut duplicate = ptr::null_mut();
        check!(
            stats,
            nv_rs_gpu_owner_create(pci, &info, &mut duplicate) == EEXIST
        );
        check!(stats, duplicate.is_null());
        check!(stats, nv_rs_gpu_owner_pending() == 2);
        // Failure gave the extra PCI reference back to this caller.
        nv_rs_pci_put(pci);
        check!(stats, wait_until(|| nv_rs_gpu_owner_pending() == 1));
        stats.gpu_registry_cleanup_retries = nv_rs_gpu_owner_retries() - probe_retry_before;

        stats.nano_timer_checks = vm_nano_timer(lease) as u32;
        check!(stats, stats.nano_timer_checks == 23);
        stats.os_event_checks = vm_os_event(lease) as u32;
        check!(stats, stats.os_event_checks == 32);
        let mut node = [0; 64];
        open_checks(&mut stats, pci, pdev, owner, lease, &mut node);
        stats.device_software_checks = vm_device_software(lease, pci) as u32;
        check!(stats, stats.device_software_checks == 16);
        let size = vm_nano_size();
        check!(stats, size > 0 && size < 1024);
        let nano = storage(size);
        check!(stats, !nano.is_null());
        check!(stats, vm_nano_hold(lease, nano) == 0);

        let size = vm_gpu_registers_size();
        check!(stats, gpu_register_checks, size > 0 && size < 1024);
        let registers = storage(size);
        check!(stats, gpu_register_checks, !registers.is_null());
        check!(
            stats,
            gpu_register_checks,
            vm_gpu_registers_acquire(lease, registers) == 0
        );
        // Register 4 is EDU's value-inversion test register.
        let mut value = 0;
        check!(
            stats,
            gpu_register_checks,
            vm_gpu_registers_write(registers, 4, 0x01020304) == 0
        );
        check!(
            stats,
            gpu_register_checks,
            vm_gpu_registers_read(registers, 4, &mut value) == 0
        );
        check!(stats, gpu_register_checks, value == !0x01020304);

        let size = vm_gpu_locked_size();
        check!(stats, gpu_operation_checks, size > 0 && size < 1024);
        let locked = storage(size);
        check!(stats, gpu_operation_checks, !locked.is_null());
        let rejected = storage(size);
        check!(stats, gpu_operation_checks, !rejected.is_null());
        check!(
            stats,
            gpu_operation_checks,
            vm_gpu_locked_acquire(lease, locked) == 0
        );
        check!(
            stats,
            vm_cold_msi_config(locked, u32::from(vm_edu_irq_allowed() == 2)) == 0
        );
        check!(
            stats,
            gpu_operation_checks,
            vm_gpu_locked_write(locked, 4, 0x11223344) == 0
        );
        check!(
            stats,
            gpu_operation_checks,
            vm_gpu_locked_read(locked, 4, &mut value) == 0
        );
        check!(stats, gpu_operation_checks, value == !0x11223344);
        let mut irqoff = [lease, rejected];
        let error = vm_nano_call_irqoff((&raw mut irqoff).cast(), try_locked_irqoff);
        check!(stats, gpu_operation_checks, error == EWOULDBLOCK);
        check!(stats, nv_rs_gpu_close(state) == EBUSY);

        let config = SysmemConfig {
            root: 1,
            parent: 2,
            object: 3,
            dma_bits: 32,
            max_segment: 4096,
            boundary_mask: u64::MAX,
            os_page: 4096,
            gpu_page: 4096,
            privilege: 0,
            cache_mode: 0,
            flags: 0,
            reserved: 0,
        };
        let size = nv_rs_sysmem_state_size();
        check!(stats, size > 0 && size < 65536);
        let sysmem = storage(size);
        check!(stats, !sysmem.is_null());
        check!(
            stats,
            sysmem.addr().is_multiple_of(nv_rs_sysmem_state_align())
        );
        let mut initialized = 0;
        check!(
            stats,
            nv_rs_sysmem_prepare(pci, state, &config, sysmem, &mut initialized) == 0
        );
        check!(stats, initialized == 1);
        let mut params = [0_u8; 128];
        let mut request = [0_u8; 48];
        for (index, value) in [1_u32, 2, 3, 0x3e].into_iter().enumerate() {
            request[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        request[16..24].copy_from_slice(&(params.as_mut_ptr().addr() as u64).to_le_bytes());
        request[32..36].copy_from_slice(&128_u32.to_le_bytes());
        check!(
            stats,
            nv_rs_sysmem_allocate(
                sysmem,
                request.as_mut_ptr().cast(),
                request.len(),
                params.as_mut_ptr().cast(),
                params.len()
            ) == 0x40
        );
        check!(stats, request[40..44] == 0x40_u32.to_le_bytes());

        let acquisition = Work::new(state);
        let acquirer = acquisition.start(acquire_thread, c"nv_rs_acquire_test");
        check!(
            stats,
            gpu_operation_checks,
            from_err_ptr(acquirer).is_ok_and(|task| !task.is_null())
        );
        check!(
            stats,
            gpu_operation_checks,
            wait_until(|| nv_rs_gpu_owner_waiters(owner) == 1)
        );
        check!(
            stats,
            gpu_operation_checks,
            !b::completion_done(acquisition.done.get())
        );
        let removal = Work::new(owner.cast());
        let remover = removal.start(remove_thread, c"nv_rs_remove_test");
        check!(
            stats,
            gpu_operation_checks,
            from_err_ptr(remover).is_ok_and(|task| !task.is_null())
        );
        check!(
            stats,
            gpu_operation_checks,
            wait_until(|| nv_rs_gpu_owner_waiters(owner) == 2)
        );
        check!(
            stats,
            gpu_operation_checks,
            !b::completion_done(removal.done.get())
        );
        check!(
            stats,
            gpu_operation_checks,
            vm_gpu_locked_acquire(lease, rejected) == ENODEV
        );
        check!(
            stats,
            gpu_operation_checks,
            vm_gpu_locked_read(locked, 4, &mut value) == ENODEV
        );
        check!(
            stats,
            gpu_register_checks,
            vm_gpu_registers_read(registers, 4, &mut value) == ENODEV
        );
        check!(
            stats,
            gpu_register_checks,
            vm_gpu_registers_write(registers, 4, 0) == ENODEV
        );
        // The owner gate closes before the PCI adapter blocks direct access.
        check!(
            stats,
            gpu_register_checks,
            nv_rs_pci_read32(pci, 0, &mut value) == 0
        );
        vm_gpu_locked_drop(locked);
        b::kfree(locked);
        b::kfree(rejected);
        check!(
            stats,
            gpu_operation_checks,
            b::wait_for_completion_timeout(removal.done.get(), HZ) != 0
        );
        check!(
            stats,
            gpu_operation_checks,
            b::kthread_stop_put(remover) == 0
        );
        check!(
            stats,
            gpu_operation_checks,
            b::wait_for_completion_timeout(acquisition.done.get(), HZ) != 0
        );
        check!(
            stats,
            gpu_operation_checks,
            acquisition.result.load(Ordering::Acquire) == ENODEV
        );
        check!(
            stats,
            gpu_operation_checks,
            b::kthread_stop_put(acquirer) == 0
        );
        check!(
            stats,
            gpu_operation_checks,
            nv_rs_pci_read32(pci, 0, &mut value) == ENODEV
        );

        let registry = vm_gpu_registry_removed(key.as_ptr());
        check!(stats, registry == 2);
        stats.gpu_registry_checks += registry as u32;
        check!(stats, open_fixture_node(&node) == ENOENT);
        check!(stats, nv_rs_gpu_owner_pending() == 1);
        check!(stats, !vm_gpu_lease_ready(lease));
        check!(stats, nv_rs_gpu_close(state) == EBUSY);
        check!(
            stats,
            nv_rs_sysmem_allocate(
                sysmem,
                request.as_mut_ptr().cast(),
                request.len(),
                params.as_mut_ptr().cast(),
                params.len()
            ) == 0x40
        );
        check!(stats, nv_rs_sysmem_close(sysmem) == 0);
        b::kfree(sysmem);

        let retry_before = nv_rs_gpu_owner_retries();
        vm_gpu_fail_closes(1);
        vm_gpu_lease_drop(lease);
        b::kfree(lease);
        check!(stats, gpu_register_checks, nv_rs_gpu_owner_pending() == 1);
        check!(
            stats,
            gpu_register_checks,
            nv_rs_gpu_owner_retries() == retry_before
        );
        vm_gpu_registers_drop(registers);
        b::kfree(registers);
        check!(stats, nv_rs_gpu_owner_pending() == 1);
        check!(stats, nv_rs_gpu_owner_retries() == retry_before);
        let nano_result = vm_nano_removed(nano);
        check!(stats, nano_result == 6);
        stats.nano_timer_checks += nano_result as u32;
        b::kfree(nano);
        check!(stats, nv_rs_gpu_owner_retries() > retry_before);
        // Shutdown must join the delayed cleanup worker without first polling it.
        nv_rs_gpu_owner_queue_destroy();
        check!(stats, nv_rs_gpu_owner_pending() == 0);
        stats.gpu_cleanup_retries = nv_rs_gpu_owner_retries() - retry_before;
        out.write(stats);
    }
}
