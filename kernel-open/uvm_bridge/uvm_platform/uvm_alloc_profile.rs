// SPDX-License-Identifier: MIT

//! Linux allocation tags for the freestanding bridge's two allocator entry points.

#[cfg(any(
    not(nv_rs_uvm_layout_alloc_tags),
    CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU
))]
use super::bindings::alloc_tag_counters;
use super::bindings::{alloc_tag, codetag, static_key, NV_RS_TASK_ALLOC_TAG_OFFSET};
use core::{arch::asm, ffi::c_void};

unsafe extern "C" {
    #[cfg(nv_rs_uvm_profile_key)]
    static mem_alloc_profiling_key: static_key;
    #[cfg(CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)]
    static mut _shared_alloc_tag: alloc_tag_counters;
    #[cfg(all(target_arch = "x86_64", nv_rs_uvm_pcpu_hot))]
    static pcpu_hot: u8;
    #[cfg(all(target_arch = "x86_64", not(nv_rs_uvm_pcpu_hot)))]
    static current_task: *mut c_void;
}

macro_rules! allocation_tag {
    ($tag:ident, $counters:ident, $accessor:ident, $function:literal) => {
        #[cfg(not(any(nv_rs_uvm_layout_alloc_tags, CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)))]
        #[unsafe(link_section = ".data..percpu")]
        static mut $counters: alloc_tag_counters = alloc_tag_counters { bytes: 0, calls: 0 };

        #[used(compiler)]
        #[unsafe(link_section = "alloc_tags")]
        static mut $tag: alloc_tag = alloc_tag {
            ct: codetag {
                flags: 0,
                lineno: line!(),
                modname: c"nvidia_rs_uvm_bridge".as_ptr(),
                function: concat!($function, "\0").as_ptr().cast(),
                filename: concat!(file!(), "\0").as_ptr().cast(),
            },
            #[cfg(CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)]
            counters: &raw mut _shared_alloc_tag,
            #[cfg(all(
                nv_rs_uvm_layout_alloc_tags,
                not(CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)
            ))]
            counters: core::ptr::null_mut(),
            #[cfg(not(any(nv_rs_uvm_layout_alloc_tags, CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)))]
            counters: &raw mut $counters,
        };

        pub(super) fn $accessor() -> *mut alloc_tag {
            &raw mut $tag
        }
    };
}

allocation_tag!(VIRTUAL_TAG, VIRTUAL_COUNTERS, virtual_tag, "allocate");
allocation_tag!(EXACT_TAG, EXACT_COUNTERS, exact_tag, "allocate_exact");

fn current() -> *mut c_void {
    let task;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        asm!("mrs {task}, sp_el0", task = out(reg) task, options(nomem, nostack, preserves_flags));
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        // pcpu_hot.current_task is its first field on kernels with pcpu_hot.
        #[cfg(not(nv_rs_uvm_pcpu_hot))]
        use self::current_task as current_symbol;
        #[cfg(nv_rs_uvm_pcpu_hot)]
        use self::pcpu_hot as current_symbol;

        #[cfg(CONFIG_SMP)]
        asm!(
            "mov {task}, gs:[rip + {current}]",
            current = sym current_symbol,
            task = out(reg) task,
            options(readonly, nostack, preserves_flags),
        );
        #[cfg(not(CONFIG_SMP))]
        asm!(
            "mov {task}, [rip + {current}]",
            current = sym current_symbol,
            task = out(reg) task,
            options(readonly, nostack, preserves_flags),
        );
    }
    task
}

pub(super) fn profile<T>(tag: *mut alloc_tag, allocate: impl FnOnce() -> T) -> T {
    #[cfg(nv_rs_uvm_profile_key)]
    if unsafe { (&raw const mem_alloc_profiling_key.enabled.counter).read_volatile() } <= 0 {
        return allocate();
    }

    // The tag is task-local, so scheduling during allocation cannot move the
    // tag to another task. Save and restore any tag from a surrounding call.
    let slot = unsafe {
        current()
            .byte_add(NV_RS_TASK_ALLOC_TAG_OFFSET as usize)
            .cast::<*mut alloc_tag>()
    };
    let old = unsafe { slot.read_volatile() };
    unsafe { slot.write_volatile(tag) };
    let result = allocate();
    #[cfg(nv_rs_uvm_alloc_profile_warn)]
    if unsafe { slot.read_volatile() } != tag {
        warn_changed_tag();
    }
    unsafe { slot.write_volatile(old) };
    result
}

#[cfg(nv_rs_uvm_alloc_profile_warn)]
#[cold]
#[inline(never)]
#[allow(binary_asm_labels)] // The kernel supplies the warning label and its matching references.
fn warn_changed_tag() {
    use super::bindings::{NV_RS_ALLOC_WARN_ENTRY_SIZE, NV_RS_ALLOC_WARN_FLAGS};
    use core::ffi::c_char;

    unsafe extern "C" {
        fn __warn_printk(format: *const c_char, ...);
    }

    #[cfg(CONFIG_DEBUG_BUGVERBOSE)]
    static FILE: [u8; file!().len() + 1] =
        *concat!(file!(), "\0").as_bytes().first_chunk().unwrap();

    // Kernel-generated x86 assembly uses AT&T syntax, where 1b refers
    // to a local label instead of a binary literal.
    #[cfg(target_arch = "x86_64")]
    macro_rules! warn_asm {
        ($template:expr, $($args:tt)*) => {
            asm!($template, options(att_syntax), $($args)*)
        };
    }
    #[cfg(target_arch = "aarch64")]
    use core::arch::asm as warn_asm;

    // The preprocessor expands the architecture template as adjacent C
    // string literals. Join those tokens the same way the kernel Rust does.
    macro_rules! concat_warn_asm {
        ($($part:literal)*) => { concat!($($part),*) };
    }

    macro_rules! warn_trap {
        ($($location:tt)*) => {
            warn_asm!(
                include!(env!("NV_RS_UVM_WARN_ASM")),
                flags = const NV_RS_ALLOC_WARN_FLAGS,
                size = const NV_RS_ALLOC_WARN_ENTRY_SIZE,
                $($location)*
            )
        };
    }

    // The trap resumes execution after the kernel reports the warning. Its
    // metadata comes from the kernel's architecture headers when available.
    unsafe {
        __warn_printk(c"current->alloc_tag was changed:\n".as_ptr());
        #[cfg(CONFIG_DEBUG_BUGVERBOSE)]
        warn_trap!(file = sym FILE, line = const line!());
        #[cfg(not(CONFIG_DEBUG_BUGVERBOSE))]
        warn_trap!();
    }
}
