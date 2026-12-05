// SPDX-License-Identifier: MIT
//! Rust traps using the active kernel's bug-table format.

macro_rules! concat_warn_asm {
    ($($part:literal)*) => { concat!($($part),*) };
}

// On x86 the kernel supplies local numeric labels in AT&T syntax.
#[cfg(target_arch = "x86_64")]
macro_rules! warn_asm {
    ($template:expr, $($args:tt)*) => {
        core::arch::asm!($template, options(att_syntax), $($args)*)
    };
}
#[cfg(target_arch = "aarch64")]
macro_rules! warn_asm {
    ($template:expr, $($args:tt)*) => {
        core::arch::asm!($template, $($args)*)
    };
}

macro_rules! emit_trap {
    ($template:literal, $flags:expr, $($location:tt)*) => {
        $crate::uvm_platform::warn_asm!(
            include!(env!($template)),
            flags = const $flags,
            size = const $crate::uvm_platform::bindings::NV_RS_WARN_ENTRY_SIZE,
            $($location)*
        )
    };
}

macro_rules! trap_at_caller {
    ($template:literal, $flags:expr, $($options:tt)*) => {{
        #[cfg(CONFIG_DEBUG_BUGVERBOSE)]
        {
            static FILE: [u8; file!().len() + 1] =
                *concat!(file!(), "\0").as_bytes().first_chunk().unwrap();

            $crate::uvm_platform::emit_trap!(
                $template, $flags, file = sym FILE, line = const line!(), $($options)*
            )
        }
        #[cfg(not(CONFIG_DEBUG_BUGVERBOSE))]
        {
            $crate::uvm_platform::emit_trap!($template, $flags, $($options)*)
        }
    }};
}

#[cfg(nv_rs_uvm_warn)]
macro_rules! warn_trap {
    ($flags:expr) => {
        $crate::uvm_platform::trap_at_caller!("NV_RS_UVM_WARN_ASM", $flags,)
    };
}

#[cfg(nv_rs_vma_legacy_bug_table)]
macro_rules! bug_trap {
    () => {
        $crate::uvm_platform::trap_at_caller!("NV_RS_UVM_BUG_ASM", 0, options(noreturn))
    };
}

#[cfg(nv_rs_vma_legacy_bug_table)]
pub(crate) use bug_trap;
#[cfg(nv_rs_uvm_warn)]
pub(crate) use warn_trap;
pub(crate) use {concat_warn_asm, emit_trap, trap_at_caller, warn_asm};
