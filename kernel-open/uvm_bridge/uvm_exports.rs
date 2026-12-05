// SPDX-License-Identifier: MIT
//! Stock UVM declarations, handle conversion, and Linux symbol exports.

#[allow(
    dead_code,
    improper_ctypes,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unreachable_pub,
    unsafe_op_in_unsafe_fn
)]
pub(super) mod abi {
    #[cfg(not(nv_rs_uvm_leaf_standalone))]
    use kernel::bindings::pci_dev;
    // CFI incorporates the C enum names even in normalized mode. Transparent
    // wrappers accept the full set of values representable by the C ABI.
    macro_rules! c_enum {
        ($name:ident, $encoding:literal) => {
            #[repr(transparent)]
            #[cfg_attr(any(nv_rs_uvm_kcfi, CONFIG_CFI), cfi_encoding = $encoding)]
            pub struct $name(pub u32);
        };
    }
    c_enum!(UvmCslOperation, "15UvmCslOperation");
    c_enum!(UVM_ACCESS_BITS_DUMP_MODE, "25UVM_ACCESS_BITS_DUMP_MODE");

    include!(env!("NV_RS_UVM_BINDINGS"));
}

#[cfg(not(nv_rs_bridge_classic_exports))]
macro_rules! export_uvm_symbol {
    ($name:ident) => {
        core::arch::global_asm!(concat!(
            ".pushsection .export_symbol,\"a\"\n",
            ".balign 8\n",
            "__export_symbol_",
            stringify!($name),
            ":\n",
            ".asciz \"\"\n",
            ".ascii \"\\0\"\n",
            ".balign 8\n",
            ".quad ",
            stringify!($name),
            "\n",
            ".popsection\n",
        ));
    };
}

#[cfg(nv_rs_bridge_classic_exports)]
macro_rules! export_uvm_symbol {
    ($name:ident) => {
        core::arch::global_asm!(concat!(
            ".pushsection __ksymtab_strings,\"aMS\",%progbits,1\n",
            "__kstrtab_",
            stringify!($name),
            ":\n",
            ".asciz \"",
            stringify!($name),
            "\"\n",
            "__kstrtabns_",
            stringify!($name),
            ":\n",
            ".asciz \"\"\n",
            ".popsection\n",
            ".pushsection \"___ksymtab+",
            stringify!($name),
            "\",\"a\"\n",
            ".balign 4\n",
            "__ksymtab_",
            stringify!($name),
            ":\n",
            ".long ",
            stringify!($name),
            " - .\n",
            ".long __kstrtab_",
            stringify!($name),
            " - .\n",
            ".long __kstrtabns_",
            stringify!($name),
            " - .\n",
            ".popsection\n",
        ));
    };
}

#[cfg(nv_rs_uvm_kcfi_plain)]
pub(super) mod c_types;

#[cfg(nv_rs_uvm_kcfi_plain)]
macro_rules! c_abi_type {
    ($(* $access:ident)* NvU8) => { $(* $access)* $crate::uvm_exports::c_types::CUChar };
    ($(* $access:ident)* NvBool) => { $(* $access)* $crate::uvm_exports::c_types::CUChar };
    ($(* $access:ident)* NvU32) => { $(* $access)* $crate::uvm_exports::c_types::CUInt };
    ($(* $access:ident)* NvHandle) => { $(* $access)* $crate::uvm_exports::c_types::CUInt };
    ($(* $access:ident)* NV_STATUS) => { $(* $access)* $crate::uvm_exports::c_types::CUInt };
    ($(* $access:ident)* NvU64) => { $(* $access)* $crate::uvm_exports::c_types::CULLong };
    ($(* $access:ident)* NvLength) => { $(* $access)* $crate::uvm_exports::c_types::CULLong };
    ($(* $access:ident)* UvmGpuPointer) => { $(* $access)* $crate::uvm_exports::c_types::CULLong };
    ($(* $access:ident)* $ty:ident) => { $(* $access)* $ty };
}

#[cfg(nv_rs_uvm_kcfi_plain)]
macro_rules! from_c_abi {
    ($value:ident; * $access:ident $($ty:tt)+) => {
        $value.cast()
    };
    ($value:ident; $ty:ident) => {
        <$ty>::from($value)
    };
}

#[cfg(nv_rs_uvm_kcfi_plain)]
macro_rules! uvm_export {
    (fn $name:ident($($parameter:ident: $(* $access:ident)* $ty:ident),* $(,)?) $(-> $ret:ident)? $body:block) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(
            $($parameter: c_abi_type!($(* $access)* $ty)),*
        ) $(-> c_abi_type!($ret))? {
            // Every changed scalar is repr(transparent) over the original
            // type. Pointers keep their address, qualification, and layout.
            $(let $parameter: $(* $access)* $ty = from_c_abi!($parameter; $(* $access)* $ty);)*
            let result $(: $ret)? = (|| $body)();
            result.into()
        }
        export_uvm_symbol!($name);
    };
}

#[cfg(not(nv_rs_uvm_kcfi_plain))]
macro_rules! uvm_export {
    (fn $name:ident($($parameter:ident: $ty:ty),* $(,)?) $(-> $ret:ty)? $body:block) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name($($parameter: $ty),*) $(-> $ret)? $body
        export_uvm_symbol!($name);
    };
}

macro_rules! uvm_abi {
    (fn $name:ident($($parameter:ident: $(* $access:ident)* $ty:ident),* $(,)?) $(-> $ret:ident)? $body:block) => {
        const _: unsafe extern "C" fn($($(* $access)* $ty),*) $(-> $ret)? = abi::$name;
        uvm_export! { fn $name($($parameter: $(* $access)* $ty),*) $(-> $ret)? $body }
    };
}

pub(super) fn handle<T>(pointer: *const T) -> u64 {
    pointer.expose_provenance() as u64
}

pub(super) fn pointer<T>(handle: u64) -> *mut T {
    core::ptr::with_exposed_provenance_mut(handle as usize)
}

unsafe extern "C" {
    pub(super) fn _printk(format: *const core::ffi::c_char, ...) -> i32;
}

macro_rules! trace_abi {
    ($format:literal $(, $arg:expr)* $(,)?) => {
        if !cfg!(nv_rs_uvm_no_printk) && crate::tracing() {
            unsafe {
                crate::uvm_exports::_printk(
                    concat!("\x016uvm_bridge: ", $format, "\n\0").as_ptr().cast()
                    $(, $arg)*
                );
            }
        }
    };
}
