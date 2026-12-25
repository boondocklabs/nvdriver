// SPDX-License-Identifier: MIT

//! Stock nvidia-modeset's RM operation table, backed by nvidia_rs.

#![cfg_attr(nv_rs_modeset_freestanding, no_std)]
#![cfg_attr(nv_rs_modeset_freestanding, feature(used_with_arg))]
#![cfg_attr(nv_rs_modeset_kcfi_plain, feature(cfi_encoding))]

use core::{
    ffi::{c_char, c_void},
    ptr,
};

#[cfg(not(nv_rs_modeset_freestanding))]
use kernel::{bindings as b, module_param::KernelParam, prelude::*};

unsafe extern "C" {
    #[cfg_attr(nv_rs_bridge_printk_plain, link_name = "printk")]
    fn _printk(format: *const c_char, ...) -> i32;
}

macro_rules! info {
    ($format:literal $(, $arg:expr)* $(,)?) => {{
        if !cfg!(nv_rs_modeset_no_printk) {
            unsafe {
                $crate::_printk(
                    concat!("\x016nvidia_rs_modeset_bridge: ", $format, "\0").as_ptr().cast()
                    $(, $arg)*
                );
            }
        }
    }};
}

#[cfg(not(nv_rs_modeset_freestanding))]
module! {
    type: Bridge,
    name: "nvidia_rs_modeset_bridge",
    description: "nvdriver RM symbol bridge for stock nvidia-modeset",
    license: "Dual MIT/GPL",
}

#[cfg(not(nv_rs_modeset_freestanding))]
struct Bridge;

#[cfg(not(nv_rs_modeset_freestanding))]
impl kernel::Module for Bridge {
    fn init(_: &'static ThisModule) -> Result<Self> {
        if unsafe { nv_rs_modeset_interface() } != FORM {
            return Err(EINVAL);
        }
        info!("loaded (RM<->Modeset bridge, interface %u)\n", FORM);
        Ok(Self)
    }
}

#[cfg(not(nv_rs_modeset_freestanding))]
impl Drop for Bridge {
    fn drop(&mut self) {
        info!("unloaded\n");
    }
}

#[used(compiler)]
#[unsafe(link_section = ".modinfo")]
static VERSION: [u8; VERSION_BYTES.len()] = {
    let mut out = [0; VERSION_BYTES.len()];
    let mut i = 0;
    while i < out.len() {
        out[i] = VERSION_BYTES[i];
        i += 1;
    }
    out
};
const VERSION_BYTES: &[u8] = concat!("version=", env!("NV_RS_MODESET_RELEASE"), "\0").as_bytes();
const FORM: u32 = if cfg!(nv_rs_modeset_615) { 615 } else { 580 };

static mut TRACE: bool = false;

#[cfg(not(nv_rs_modeset_freestanding))]
#[used(compiler)]
#[unsafe(link_section = "__param")]
static DEBUG_TRACE: KernelParam = KernelParam::new(b::kernel_param {
    name: c"debug_trace".as_ptr().cast(),
    mod_: &raw mut b::__this_module,
    ops: &raw const b::param_ops_bool,
    perm: 0o644,
    level: -1,
    flags: 0,
    __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
        arg: (&raw mut TRACE).cast(),
    },
});

#[used(compiler)]
#[unsafe(link_section = ".modinfo")]
static TRACE_DESCRIPTION: [u8;
    b"parm=debug_trace:Enable verbose dmesg tracing of nvidia_get_rm_ops and RM ops\0".len()] =
    *b"parm=debug_trace:Enable verbose dmesg tracing of nvidia_get_rm_ops and RM ops\0";

#[used(compiler)]
#[unsafe(link_section = ".modinfo")]
static TRACE_TYPE: [u8; 26] = *b"parmtype=debug_trace:bool\0";

#[cfg(nv_rs_modeset_kcfi_plain)]
mod c_types;
#[cfg(nv_rs_modeset_kcfi_plain)]
use c_types::{CInt, CUnsigned};

#[cfg(not(nv_rs_modeset_kcfi_plain))]
type CInt = i32;
#[cfg(not(nv_rs_modeset_kcfi_plain))]
type CUnsigned = u32;

// These names match the C tags and anonymous typedef names in
// nv_modeset_abi.h. KCFI includes them in the callback type IDs.
#[cfg(all(nv_rs_modeset_615, nv_rs_modeset_kcfi_plain))]
use c_types::NvBool;
#[cfg(all(nv_rs_modeset_615, not(nv_rs_modeset_kcfi_plain)))]
type NvBool = u8;

#[allow(non_camel_case_types)]
#[repr(C)]
struct nvidia_stack_s {
    opaque: [u8; 0],
}

#[allow(non_camel_case_types)]
#[repr(C)]
struct nv_gpu_info_t {
    opaque: [u8; 0],
}

#[allow(non_camel_case_types)]
#[repr(C)]
struct nvidia_modeset_callbacks_t {
    opaque: [u8; 0],
}

#[allow(non_camel_case_types)]
#[repr(C)]
struct nvidia_modeset_rm_ops_t {
    version: *const c_char,
    allow_write_combining: u8,
    alloc_stack: Option<unsafe extern "C" fn(*mut *mut nvidia_stack_s) -> CInt>,
    free_stack: Option<unsafe extern "C" fn(*mut nvidia_stack_s)>,
    enumerate_gpus: Option<unsafe extern "C" fn(*mut nv_gpu_info_t) -> CUnsigned>,
    #[cfg(not(nv_rs_modeset_615))]
    open_gpu: Option<unsafe extern "C" fn(CUnsigned, *mut nvidia_stack_s) -> CInt>,
    #[cfg(nv_rs_modeset_615)]
    open_gpu: Option<unsafe extern "C" fn(CUnsigned, *mut nvidia_stack_s, NvBool) -> CInt>,
    #[cfg(not(nv_rs_modeset_615))]
    close_gpu: Option<unsafe extern "C" fn(CUnsigned, *mut nvidia_stack_s)>,
    #[cfg(nv_rs_modeset_615)]
    close_gpu: Option<unsafe extern "C" fn(CUnsigned, *mut nvidia_stack_s, NvBool)>,
    op: Option<unsafe extern "C" fn(*mut nvidia_stack_s, *mut c_void)>,
    set_callbacks: Option<unsafe extern "C" fn(*const nvidia_modeset_callbacks_t) -> CInt>,
}

const _: () = assert!(core::mem::size_of::<nvidia_modeset_rm_ops_t>() == 72);

unsafe extern "C" {
    fn nv_rs_modeset_get_rm_ops_form(ops: *mut c_void, form: u32) -> u32;
    fn nv_rs_modeset_interface() -> u32;
    fn nv_rs_modeset_alloc_stack(sp: *mut *mut c_void) -> i32;
    fn nv_rs_modeset_free_stack(sp: *mut c_void);
    fn nv_rs_modeset_enumerate_gpus(info: *mut c_void) -> u32;
    fn nv_rs_modeset_open_gpu_reset_aware(gpu: u32, stack: *mut c_void, reset: u8) -> i32;
    fn nv_rs_modeset_close_gpu_reset_aware(gpu: u32, stack: *mut c_void, reset: u8);
    fn nv_rs_modeset_op(stack: *mut c_void, command: *mut c_void);
    fn nv_rs_modeset_set_callbacks(callbacks: *const c_void) -> i32;
}

fn tracing() -> bool {
    !cfg!(nv_rs_modeset_no_printk) && unsafe { ptr::read_volatile(&raw const TRACE) }
}

unsafe extern "C" fn alloc_stack(stack: *mut *mut nvidia_stack_s) -> CInt {
    unsafe { nv_rs_modeset_alloc_stack(stack.cast()) }.into()
}

unsafe extern "C" fn free_stack(stack: *mut nvidia_stack_s) {
    unsafe { nv_rs_modeset_free_stack(stack.cast()) };
}

unsafe extern "C" fn enumerate(info: *mut nv_gpu_info_t) -> CUnsigned {
    let count = unsafe { nv_rs_modeset_enumerate_gpus(info.cast()) };
    if tracing() {
        info!("enumerate_gpus -> %u\n", count);
    }
    count.into()
}

unsafe extern "C" fn open(gpu: CUnsigned, stack: *mut nvidia_stack_s, #[cfg(nv_rs_modeset_615)] reset: NvBool) -> CInt {
    #[cfg(not(nv_rs_modeset_615))]
    let reset = 0;
    #[cfg(all(nv_rs_modeset_615, nv_rs_modeset_kcfi_plain))]
    let reset = reset.0;
    let gpu: u32 = gpu.into();
    let status = unsafe { nv_rs_modeset_open_gpu_reset_aware(gpu, stack.cast(), reset) };
    if tracing() {
        info!("open_gpu(0x%x) -> %d\n", gpu, status);
    }
    status.into()
}

unsafe extern "C" fn close(gpu: CUnsigned, stack: *mut nvidia_stack_s, #[cfg(nv_rs_modeset_615)] reset: NvBool) {
    #[cfg(not(nv_rs_modeset_615))]
    let reset = 0;
    #[cfg(all(nv_rs_modeset_615, nv_rs_modeset_kcfi_plain))]
    let reset = reset.0;
    let gpu: u32 = gpu.into();
    if tracing() {
        info!("close_gpu(0x%x)\n", gpu);
    }
    unsafe { nv_rs_modeset_close_gpu_reset_aware(gpu, stack.cast(), reset) };
}

unsafe fn word(command: *const c_void, index: usize) -> u32 {
    unsafe { command.cast::<u32>().add(index).read_unaligned() }
}

unsafe fn trace(command: *mut c_void, op: u32) {
    let field = |index: usize| unsafe { word(command, index) };
    match op {
        0x15 => {
            let class = field(5);
            let suffix = if class == 0x73 || class & 0xf0 == 0x70 {
                c" [DISP]"
            } else {
                c""
            };
            info!(
                "op(ALLOC hRoot=0x%x hParent=0x%x hNew=0x%x hClass=0x%x%s) -> status=0x%x\n",
                field(2),
                field(3),
                field(4),
                class,
                suffix.as_ptr(),
                field(12),
            );
        }
        0x36 => {
            let control = field(4);
            let suffix = if control >> 16 == 0x73 {
                c" [NV0073]"
            } else {
                c""
            };
            info!(
                "op(CTRL hClient=0x%x hObj=0x%x cmd=0x%x%s sz=%u) -> status=0x%x\n",
                field(2),
                field(3),
                control,
                suffix.as_ptr(),
                field(8),
                field(9),
            );
        }
        0x00 => {
            info!(
                "op(FREE hRoot=0x%x hObj=0x%x) -> status=0x%x\n",
                field(2),
                field(4),
                field(5),
            );
        }
        0x02 => {
            info!(
                "op(ALLOC_MEM hRoot=0x%x hParent=0x%x hObj=0x%x hClass=0x%x)\n",
                field(2),
                field(3),
                field(4),
                field(5),
            );
        }
        0x20 => {
            info!("op(VID_HEAP_CONTROL)\n");
        }
        0x21 | 0x22 | 0x2e | 0x2f => {
            let (name, object) = match op {
                0x21 => (c"MAP_MEM", c"hMem"),
                0x22 => (c"UNMAP_MEM", c"hMem"),
                0x2e => (c"MAP_MEM_DMA", c"hDma"),
                _ => (c"UNMAP_MEM_DMA", c"hDma"),
            };
            info!(
                "op(%s hClient=0x%x hDev=0x%x %s=0x%x)\n",
                name.as_ptr(),
                field(2),
                field(3),
                object.as_ptr(),
                field(4),
            );
        }
        0x37 => {
            info!(
                "op(DUP_OBJ hClient=0x%x hParent=0x%x hObj=0x%x)\n",
                field(2),
                field(3),
                field(4),
            );
        }
        _ => {
            info!("op(cmd=0x%x)\n", op);
        }
    }
}

unsafe extern "C" fn dispatch(stack: *mut nvidia_stack_s, command: *mut c_void) {
    unsafe {
        let op = if command.is_null() {
            u32::MAX
        } else {
            word(command, 0)
        };
        nv_rs_modeset_op(stack.cast(), command);
        if tracing() && !command.is_null() {
            trace(command, op);
        }
    }
}

unsafe extern "C" fn callbacks(value: *const nvidia_modeset_callbacks_t) -> CInt {
    let status = unsafe { nv_rs_modeset_set_callbacks(value.cast()) };
    if tracing() {
        info!("set_callbacks(%ps) -> %d\n", value, status);
    }
    status.into()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nvidia_get_rm_ops(ops: *mut nvidia_modeset_rm_ops_t) -> CUnsigned {
    let status = unsafe {
        let status = nv_rs_modeset_get_rm_ops_form(ops.cast(), FORM);
        if status == 0 && !ops.is_null() {
            (*ops).alloc_stack = Some(alloc_stack);
            (*ops).free_stack = Some(free_stack);
            (*ops).enumerate_gpus = Some(enumerate);
            (*ops).open_gpu = Some(open);
            (*ops).close_gpu = Some(close);
            (*ops).op = Some(dispatch);
            (*ops).set_callbacks = Some(callbacks);
        }
        status
    };
    if tracing() {
        info!("nvidia_get_rm_ops -> 0x%x\n", status);
    }
    status.into()
}

#[cfg(nv_rs_modeset_freestanding)]
mod freestanding;
#[cfg(nv_rs_modeset_legacy_cfi)]
mod legacy_cfi;

#[cfg(not(nv_rs_bridge_classic_exports))]
core::arch::global_asm!(
    ".pushsection .export_symbol,\"a\"",
    ".balign 8",
    "__export_symbol_nvidia_get_rm_ops:",
    ".asciz \"\"",
    ".ascii \"\\0\"",
    ".balign 8",
    ".quad nvidia_get_rm_ops",
    ".popsection",
);

#[cfg(nv_rs_bridge_classic_exports)]
#[macro_use]
#[path = "../bridge_classic_exports.rs"]
mod classic_exports;

#[cfg(nv_rs_bridge_classic_exports)]
export_classic_symbol!(nvidia_get_rm_ops);
