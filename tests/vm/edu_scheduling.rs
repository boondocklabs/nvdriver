// SPDX-License-Identifier: MIT

//! Independent scheduling and host-context checks for the x86-64 KVM guest.

use core::{
    arch::asm,
    ffi::c_void,
    mem::MaybeUninit,
    ptr, slice,
    sync::atomic::{AtomicU32, Ordering},
};
use kernel::{bindings as b, static_lock_class, task::Task};

const HARDIRQ: u32 = 1;
const IN_INTERRUPT: u32 = 2;
const IRQS_DISABLED: u32 = 4;
const ATOMIC: u32 = 8;
const SOFTIRQ_DISABLE_OFFSET: u32 = 2 * (1 << b::SOFTIRQ_SHIFT);

static HOST_CHECKS: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct ThreadContext {
    thread_id: u64,
    cpu: u32,
    in_interrupt: u32,
}

unsafe extern "C" {
    fn nv_rs_os_context() -> u32;
    fn nv_rs_clock_store_process_context() -> bool;
    fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void;
    fn nv_rs_clock_store_free(buffer: *mut c_void) -> i32;
    fn nv_rs_thread_current(context: *mut ThreadContext) -> i32;
    fn nv_rs_thread_cpu_id_limit() -> u32;

    #[cfg(CONFIG_TRACE_IRQFLAGS)]
    fn trace_hardirqs_off();
    #[cfg(CONFIG_TRACE_IRQFLAGS)]
    fn trace_hardirqs_on();

    #[cfg(any(CONFIG_PREEMPT_RT, CONFIG_TRACE_IRQFLAGS))]
    fn __local_bh_disable_ip(ip: usize, count: u32);

    #[cfg(all(
        not(any(CONFIG_PREEMPT_RT, CONFIG_TRACE_IRQFLAGS)),
        any(CONFIG_DEBUG_PREEMPT, CONFIG_TRACE_PREEMPT_TOGGLE)
    ))]
    fn preempt_count_add(count: i32);

    #[cfg(all(CONFIG_PREEMPT_RT, CONFIG_DEBUG_SPINLOCK))]
    fn __raw_spin_lock_init(
        lock: *mut b::raw_spinlock_t,
        name: *const kernel::ffi::c_char,
        key: *mut b::lock_class_key,
        inner: i16,
    );
}

// The fixture runs under KVM. Use the guest CPU's interrupt flag so the
// IRQ-only assertion remains independent of Linux's preemption counter.
struct IrqGuard {
    enabled: bool,
}

impl IrqGuard {
    fn disable() -> Self {
        let flags: usize;
        // SAFETY: Execution is in the guest kernel. Balance the stack and
        // restore the prior interrupt flag in Drop.
        unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
        let enabled = flags & (1 << b::X86_EFLAGS_IF_BIT) != 0;
        #[cfg(CONFIG_TRACE_IRQFLAGS)]
        if enabled {
            unsafe { trace_hardirqs_off() };
        }
        Self { enabled }
    }
}

impl Drop for IrqGuard {
    fn drop(&mut self) {
        if self.enabled {
            #[cfg(CONFIG_TRACE_IRQFLAGS)]
            unsafe {
                trace_hardirqs_on()
            };
            // SAFETY: The entry state had interrupts enabled. No register
            // state other than the CPU's interrupt flag is changed.
            unsafe { asm!("sti", options(nostack)) };
        }
    }
}

#[no_mangle]
unsafe extern "C" fn vm_nano_call_irqoff(
    context: *mut c_void,
    call: unsafe extern "C" fn(*mut c_void) -> i32,
) -> i32 {
    let _irq = IrqGuard::disable();
    // SAFETY: The fixture caller supplies a callback valid with IRQs off.
    unsafe { call(context) }
}

#[no_mangle]
extern "C" fn vm_edu_hardirq_context_matches() -> bool {
    // The independent expectation comes from the real EDU hard IRQ entry.
    unsafe { nv_rs_os_context() == HARDIRQ | IN_INTERRUPT | IRQS_DISABLED | ATOMIC }
}

fn while_bottom_halves_disabled() -> u32 {
    let ip = while_bottom_halves_disabled as *const () as usize;
    // SAFETY: Pair Linux's exact bottom-half count increment with its
    // exported enable path, which also runs any pending softirqs.
    unsafe {
        #[cfg(any(CONFIG_PREEMPT_RT, CONFIG_TRACE_IRQFLAGS))]
        __local_bh_disable_ip(ip, SOFTIRQ_DISABLE_OFFSET);
        #[cfg(all(
            not(any(CONFIG_PREEMPT_RT, CONFIG_TRACE_IRQFLAGS)),
            any(CONFIG_DEBUG_PREEMPT, CONFIG_TRACE_PREEMPT_TOGGLE)
        ))]
        preempt_count_add(SOFTIRQ_DISABLE_OFFSET as i32);
        #[cfg(not(any(
            CONFIG_PREEMPT_RT,
            CONFIG_TRACE_IRQFLAGS,
            CONFIG_DEBUG_PREEMPT,
            CONFIG_TRACE_PREEMPT_TOGGLE
        )))]
        {
            #[cfg(CONFIG_SMP)]
            asm!(
                "add dword ptr gs:[rip + {counter}], {offset}",
                counter = sym b::__preempt_count,
                offset = const SOFTIRQ_DISABLE_OFFSET,
                options(nostack),
            );
            #[cfg(not(CONFIG_SMP))]
            asm!(
                "add dword ptr [rip + {counter}], {offset}",
                counter = sym b::__preempt_count,
                offset = const SOFTIRQ_DISABLE_OFFSET,
                options(nostack),
            );
        }

        let actual = nv_rs_os_context();
        b::__local_bh_enable_ip(ip, SOFTIRQ_DISABLE_OFFSET);
        actual
    }
}

#[cfg(not(CONFIG_PREEMPT_RT))]
fn while_preemption_disabled() -> u32 {
    let lock = kernel::types::Opaque::<b::spinlock_t>::uninit();
    // SAFETY: This private lock stays at its initialized address and enables
    // preemption again on unlock.
    unsafe {
        let lock = lock.get();
        b::__spin_lock_init(
            lock,
            c"edu_preempt".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::spin_lock(lock);
        let actual = nv_rs_os_context();
        b::spin_unlock(lock);
        actual
    }
}

#[cfg(CONFIG_PREEMPT_RT)]
fn while_preemption_disabled() -> u32 {
    // On RT only the raw spinlock retains the non-preemptible semantics.
    let mut lock = b::raw_spinlock_t::default();
    unsafe {
        #[cfg(CONFIG_DEBUG_SPINLOCK)]
        __raw_spin_lock_init(
            &mut lock,
            c"edu_preempt".as_ptr().cast(),
            static_lock_class!().as_ptr(),
            b::lockdep_wait_type_LD_WAIT_SPIN as i16,
        );
        b::_raw_spin_lock(&mut lock);
        let actual = nv_rs_os_context();
        b::_raw_spin_unlock(&mut lock);
        actual
    }
}

#[no_mangle]
extern "C" fn vm_edu_scheduling_context_transitions() -> bool {
    let process = unsafe { nv_rs_os_context() };
    let irq_disabled = {
        let _irq = IrqGuard::disable();
        unsafe { nv_rs_os_context() }
    };
    let bh_disabled = while_bottom_halves_disabled();
    let preempt_disabled = while_preemption_disabled();

    let bh_expected = if cfg!(CONFIG_PREEMPT_RT) {
        IN_INTERRUPT
    } else {
        IN_INTERRUPT | ATOMIC
    };
    let preempt_expected = if cfg!(CONFIG_PREEMPT_COUNT) {
        ATOMIC
    } else {
        0
    };
    process == 0
        && irq_disabled == IRQS_DISABLED
        && bh_disabled == bh_expected
        && preempt_disabled == preempt_expected
}

macro_rules! check {
    ($checks:ident, $condition:expr) => {
        assert!($condition, "NV_RS_VM_FAIL {}", stringify!($condition));
        $checks += 1;
    };
}

#[no_mangle]
extern "C" fn vm_edu_host_checks() {
    let mut checks = 0;
    // SAFETY: Module initialization runs in process context. Allocation and
    // free are paired, and the IRQ-only checks invoke deliberate rejections.
    unsafe {
        check!(checks, nv_rs_clock_store_process_context());
        check!(checks, nv_rs_clock_store_alloc(0).is_null());
        let buffer = nv_rs_clock_store_alloc(b::PAGE_SIZE);
        check!(checks, !buffer.is_null());
        check!(
            checks,
            slice::from_raw_parts(buffer.cast::<u8>(), b::PAGE_SIZE)
                .iter()
                .all(|&byte| byte == 0)
        );
        check!(checks, nv_rs_clock_store_free(buffer) == 0);
        {
            let _irq = IrqGuard::disable();
            check!(checks, !nv_rs_clock_store_process_context());
            check!(checks, nv_rs_clock_store_alloc(8).is_null());
            check!(
                checks,
                nv_rs_clock_store_free(ptr::null_mut()) == -(b::EWOULDBLOCK as i32)
            );
        }

        let mut context = MaybeUninit::uninit();
        check!(
            checks,
            nv_rs_thread_current(ptr::null_mut()) == -(b::EINVAL as i32)
        );
        check!(checks, nv_rs_thread_current(context.as_mut_ptr()) == 0);
        let context = context.assume_init();
        check!(
            checks,
            context.thread_id == (*Task::current_raw()).pid as u64
                && context.in_interrupt == 0
                && context.cpu < nv_rs_thread_cpu_id_limit()
        );
    }
    HOST_CHECKS.store(checks, Ordering::Release);
}

#[no_mangle]
extern "C" fn vm_edu_host_check_count() -> u32 {
    HOST_CHECKS.load(Ordering::Acquire)
}
