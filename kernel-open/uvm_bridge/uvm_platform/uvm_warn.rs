// SPDX-License-Identifier: MIT
//! Resumable warning traps using the active kernel's bug-table format.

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

macro_rules! emit_warn {
    ($flags:expr, $($location:tt)*) => {{
        $crate::uvm_platform::warn_asm!(
            include!(env!("NV_RS_UVM_WARN_ASM")),
            flags = const $flags,
            size = const $crate::uvm_platform::bindings::NV_RS_WARN_ENTRY_SIZE,
            $($location)*
        );
    }};
}

macro_rules! warn_trap {
    ($flags:expr) => {{
        #[cfg(CONFIG_DEBUG_BUGVERBOSE)]
        static FILE: [u8; file!().len() + 1] =
            *concat!(file!(), "\0").as_bytes().first_chunk().unwrap();

        #[cfg(CONFIG_DEBUG_BUGVERBOSE)]
        $crate::uvm_platform::emit_warn!($flags, file = sym FILE, line = const line!());
        #[cfg(not(CONFIG_DEBUG_BUGVERBOSE))]
        $crate::uvm_platform::emit_warn!($flags,);
    }};
}

pub(crate) use {concat_warn_asm, emit_warn, warn_asm, warn_trap};
