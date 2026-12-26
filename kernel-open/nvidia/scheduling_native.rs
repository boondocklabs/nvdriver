// SPDX-License-Identifier: MIT

//! Linux scheduling primitives for the existing driver policy.

use core::arch::asm;
#[cfg(any(target_arch = "aarch64", CONFIG_XEN_PV, CONFIG_PREEMPT_RT))]
use core::ptr;
use kernel::bindings;

const fn field_mask(bits: u32, shift: u32) -> u32 {
    ((1 << bits) - 1) << shift
}

const SOFTIRQ_MASK: u32 = field_mask(bindings::SOFTIRQ_BITS, bindings::SOFTIRQ_SHIFT);
const HARDIRQ_MASK: u32 = field_mask(bindings::HARDIRQ_BITS, bindings::HARDIRQ_SHIFT);
const NMI_MASK: u32 = field_mask(
    if cfg!(CONFIG_HAS_SEPARATE_PREEMPT_RESCHED_BITS) {
        4
    } else {
        1
    },
    bindings::NMI_SHIFT,
);

#[cfg(target_arch = "x86_64")]
fn preempt_count() -> u32 {
    let count: u32;
    // SAFETY: Match x86's current-CPU access to the low word of __preempt_count.
    // The segment override selects the executing CPU even in migratable context.
    unsafe {
        #[cfg(CONFIG_SMP)]
        asm!(
            "mov {count:e}, gs:[rip + {counter}]",
            count = out(reg) count,
            counter = sym bindings::__preempt_count,
            options(nostack, readonly, preserves_flags),
        );
        #[cfg(not(CONFIG_SMP))]
        asm!(
            "mov {count:e}, [rip + {counter}]",
            count = out(reg) count,
            counter = sym bindings::__preempt_count,
            options(nostack, readonly, preserves_flags),
        );
    }
    if cfg!(CONFIG_HAS_SEPARATE_PREEMPT_RESCHED_BITS) {
        count
    } else {
        // Without a separate reschedule word, bit 31 isn't part of the count.
        count & !(1 << 31)
    }
}

#[cfg(target_arch = "aarch64")]
fn preempt_count() -> u32 {
    // On arm64 the low-level thread state is embedded in the current task.
    let task = kernel::task::Task::current_raw();
    unsafe { ptr::read_volatile(&raw const (*task).thread_info.__bindgen_anon_1.preempt.count) }
}

#[cfg(all(target_arch = "x86_64", CONFIG_XEN_PV))]
fn xen_irq_flags() -> u64 {
    #[cfg(CONFIG_MITIGATION_RETPOLINE)]
    unsafe extern "C" {
        fn __x86_indirect_thunk_rax();
    }

    // SAFETY: Xen installs its initialized, callee-save save_fl operation in
    // pv_ops at boot. Like PVOP_CALLEE0, call the assembly ABI with RAX as the
    // result and avoid a CFI-typed indirect call to its untyped entry point.
    unsafe {
        let save = ptr::read_volatile(&raw const bindings::pv_ops.irq.save_fl.func);
        let flags: u64;
        #[cfg(CONFIG_MITIGATION_RETPOLINE)]
        asm!(
            "call {thunk}",
            thunk = sym __x86_indirect_thunk_rax,
            inlateout("rax") save as u64 => flags,
        );
        #[cfg(not(CONFIG_MITIGATION_RETPOLINE))]
        asm!("call rax", inlateout("rax") save as u64 => flags);
        flags
    }
}

#[cfg(target_arch = "x86_64")]
fn irqs_disabled() -> bool {
    #[cfg(CONFIG_XEN_PV)]
    // SAFETY: The domain type is set during boot and is stable after module load.
    if unsafe { ptr::read_volatile(&raw const bindings::xen_domain_type) }
        == bindings::xen_domain_type_XEN_PV_DOMAIN
    {
        return xen_irq_flags() & (1 << bindings::X86_EFLAGS_IF_BIT) == 0;
    }

    let flags: u64;
    // SAFETY: Read RFLAGS like native_save_fl, balancing the temporary stack slot.
    unsafe { asm!("pushfq", "pop {}", out(reg) flags, options(preserves_flags)) };
    flags & (1 << bindings::X86_EFLAGS_IF_BIT) == 0
}

#[cfg(target_arch = "aarch64")]
fn irqs_disabled() -> bool {
    // ARM64_HAS_GIC_PRIO_MASKING is fixed during boot. With this capability Linux
    // masks interrupts through ICC_PMR_EL1. Other systems use DAIF.I.
    let capability = bindings::ARM64_HAS_GIC_PRIO_MASKING;
    let word = unsafe {
        let bitmap = (&raw const bindings::system_cpucaps).cast::<usize>();
        ptr::read_volatile(bitmap.add((capability / usize::BITS) as usize))
    };
    let flags: u64;
    if word & (1usize << (capability % usize::BITS)) != 0 {
        unsafe {
            asm!("mrs {}, s3_0_c4_c6_0", out(reg) flags, options(nomem, nostack, preserves_flags))
        };
        return flags != u64::from(bindings::GIC_PRIO_IRQON);
    }
    unsafe { asm!("mrs {}, daif", out(reg) flags, options(nomem, nostack, preserves_flags)) };
    flags & u64::from(bindings::PSR_I_BIT) != 0
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_os_context() -> u32 {
    let count = preempt_count();
    let hardirq = count & HARDIRQ_MASK != 0;
    #[cfg(not(CONFIG_PREEMPT_RT))]
    let softirq = count & SOFTIRQ_MASK;
    #[cfg(CONFIG_PREEMPT_RT)]
    // PREEMPT_RT tracks softirq disabling on the current task.
    let softirq = unsafe {
        let task = kernel::task::Task::current_raw();
        ptr::read_volatile(&raw const (*task).softirq_disable_cnt) as u32 & SOFTIRQ_MASK
    };
    let interrupt = (count & (HARDIRQ_MASK | NMI_MASK)) != 0 || softirq != 0;
    let irqs_disabled = irqs_disabled();
    let atomic = count != 0;

    u32::from(hardirq)
        | (u32::from(interrupt) << 1)
        | (u32::from(irqs_disabled) << 2)
        | (u32::from(atomic) << 3)
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_os_busy_ms(ms: u32) {
    // mdelay() with a runtime argument performs separate millisecond delays.
    for _ in 0..ms {
        unsafe { bindings::__udelay(1000) };
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_os_busy_us(us: u32) {
    busy_us(us)
}

pub(crate) fn busy_us(us: u32) {
    // SAFETY: a scalar delay with no pointer arguments.
    unsafe { bindings::__udelay(us as _) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_os_schedule_tick() {
    // The caller verified process context. There is no wait condition paired
    // with setting the task state, so use the kernel's one-tick sleep API.
    unsafe { bindings::schedule_timeout_interruptible(1) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_os_illegal_yield() {
    unsafe {
        bindings::_printk(
            c"\x013nvidia_rs: attempted CPU yield in atomic or interrupt context\n"
                .as_ptr()
                .cast(),
        );
    }
}

/// Event context sampled before the ring buffer disables preemption.
#[cfg(all(nv_rs_unified, CONFIG_EVENT_TRACING))]
pub(crate) fn trace_context() -> u32 {
    let count = preempt_count();
    #[cfg(not(CONFIG_PREEMPT_RT))]
    let softirq = count & SOFTIRQ_MASK;
    #[cfg(CONFIG_PREEMPT_RT)]
    // SAFETY: The current task is live while we sample its softirq state.
    let softirq = unsafe {
        ptr::read_volatile(&raw const (*kernel::task::Task::current_raw()).softirq_disable_cnt)
            as u32 & SOFTIRQ_MASK
    };
    let flags = u32::from(irqs_disabled())
        | (u32::from(count & HARDIRQ_MASK != 0) << 3)
        | (u32::from(softirq & (1 << bindings::SOFTIRQ_SHIFT) != 0) << 4)
        | (u32::from(count & NMI_MASK != 0) << 6)
        | (u32::from(softirq >> (bindings::SOFTIRQ_SHIFT + 1) != 0) << 7);
    (flags << 16) | (count & 0xff).min(15)
}
