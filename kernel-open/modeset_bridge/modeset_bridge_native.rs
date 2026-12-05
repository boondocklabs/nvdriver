// SPDX-License-Identifier: MIT

//! Stock nvidia-modeset's RM operation table, backed by nvidia_rs.

use core::{ffi::c_void, ptr};
use kernel::{bindings as b, ffi::c_char, module_param::KernelParam, prelude::*};

module! {
    type: Bridge,
    name: "nvidia_rs_modeset_bridge",
    description: "nvdriver RM symbol bridge for stock nvidia-modeset",
    license: "Dual MIT/GPL",
}

struct Bridge;

impl kernel::Module for Bridge {
    fn init(_: &'static ThisModule) -> Result<Self> {
        pr_info!("loaded (580.178.04 RM<->Modeset bridge)\n");
        Ok(Self)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        pr_info!("unloaded\n");
    }
}

#[used(compiler)]
#[link_section = ".modinfo"]
static VERSION: [u8; 19] = *b"version=580.178.04\0";

static mut TRACE: bool = false;

#[used(compiler)]
#[link_section = "__param"]
static DEBUG_TRACE: KernelParam = KernelParam::new(b::kernel_param {
    name: c"debug_trace".as_ptr().cast(),
    mod_: &raw mut b::__this_module,
    ops: &raw const b::param_ops_bool,
    perm: 0o644,
    level: -1,
    flags: 0,
    __bindgen_anon_1: b::kernel_param__bindgen_ty_1 { arg: (&raw mut TRACE).cast() },
});

#[used(compiler)]
#[link_section = ".modinfo"]
static TRACE_DESCRIPTION: [u8; b"parm=debug_trace:Enable verbose dmesg tracing of nvidia_get_rm_ops and RM ops\0".len()] =
    *b"parm=debug_trace:Enable verbose dmesg tracing of nvidia_get_rm_ops and RM ops\0";

#[used(compiler)]
#[link_section = ".modinfo"]
static TRACE_TYPE: [u8; 26] = *b"parmtype=debug_trace:bool\0";

#[repr(C)]
struct Operations {
    version: *const c_char,
    allow_write_combining: u8,
    alloc_stack: Option<unsafe extern "C" fn(*mut *mut c_void) -> i32>,
    free_stack: Option<unsafe extern "C" fn(*mut c_void)>,
    enumerate_gpus: Option<unsafe extern "C" fn(*mut c_void) -> u32>,
    open_gpu: Option<unsafe extern "C" fn(u32, *mut c_void) -> i32>,
    close_gpu: Option<unsafe extern "C" fn(u32, *mut c_void)>,
    op: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    set_callbacks: Option<unsafe extern "C" fn(*const c_void) -> i32>,
}

const _: () = assert!(core::mem::size_of::<Operations>() == 72);

unsafe extern "C" {
    fn nv_rs_modeset_get_rm_ops(ops: *mut Operations) -> u32;
    fn nv_rs_modeset_enumerate_gpus(info: *mut c_void) -> u32;
    fn nv_rs_modeset_open_gpu(gpu: u32, stack: *mut c_void) -> i32;
    fn nv_rs_modeset_close_gpu(gpu: u32, stack: *mut c_void);
    fn nv_rs_modeset_op(stack: *mut c_void, command: *mut c_void);
    fn nv_rs_modeset_set_callbacks(callbacks: *const c_void) -> i32;
}

fn tracing() -> bool {
    unsafe { ptr::read_volatile(&raw const TRACE) }
}

unsafe extern "C" fn enumerate(info: *mut c_void) -> u32 {
    let count = unsafe { nv_rs_modeset_enumerate_gpus(info) };
    if tracing() {
        pr_info!("enumerate_gpus -> {}\n", count);
    }
    count
}

unsafe extern "C" fn open(gpu: u32, stack: *mut c_void) -> i32 {
    let status = unsafe { nv_rs_modeset_open_gpu(gpu, stack) };
    if tracing() {
        pr_info!("open_gpu(0x{:x}) -> {}\n", gpu, status);
    }
    status
}

unsafe extern "C" fn close(gpu: u32, stack: *mut c_void) {
    if tracing() {
        pr_info!("close_gpu(0x{:x})\n", gpu);
    }
    unsafe { nv_rs_modeset_close_gpu(gpu, stack) };
}

unsafe fn word(command: *const c_void, index: usize) -> u32 {
    unsafe { command.cast::<u32>().add(index).read_unaligned() }
}

unsafe fn trace(command: *mut c_void, op: u32) {
    let field = |index: usize| unsafe { word(command, index) };
    match op {
        0x15 => {
            let class = field(5);
            let suffix = if class == 0x73 || class & 0xf0 == 0x70 { " [DISP]" } else { "" };
            pr_info!(
                "op(ALLOC hRoot=0x{:x} hParent=0x{:x} hNew=0x{:x} hClass=0x{:x}{}) -> status=0x{:x}\n",
                field(2), field(3), field(4), class, suffix, field(8),
            );
        }
        0x36 => {
            let control = field(4);
            let suffix = if control >> 16 == 0x73 { " [NV0073]" } else { "" };
            pr_info!(
                "op(CTRL hClient=0x{:x} hObj=0x{:x} cmd=0x{:x}{} sz={}) -> status=0x{:x}\n",
                field(2), field(3), control, suffix, field(8), field(9),
            );
        }
        0x00 => pr_info!(
            "op(FREE hRoot=0x{:x} hObj=0x{:x}) -> status=0x{:x}\n",
            field(2), field(4), field(5),
        ),
        0x02 => pr_info!(
            "op(ALLOC_MEM hRoot=0x{:x} hParent=0x{:x} hObj=0x{:x} hClass=0x{:x})\n",
            field(2), field(3), field(4), field(5),
        ),
        0x20 => pr_info!("op(VID_HEAP_CONTROL)\n"),
        0x21 | 0x22 | 0x2e | 0x2f => {
            let (name, object) = match op {
                0x21 => ("MAP_MEM", "hMem"),
                0x22 => ("UNMAP_MEM", "hMem"),
                0x2e => ("MAP_MEM_DMA", "hDma"),
                _ => ("UNMAP_MEM_DMA", "hDma"),
            };
            pr_info!(
                "op({} hClient=0x{:x} hDev=0x{:x} {}=0x{:x})\n",
                name, field(2), field(3), object, field(4),
            );
        }
        0x37 => pr_info!(
            "op(DUP_OBJ hClient=0x{:x} hParent=0x{:x} hObj=0x{:x})\n",
            field(2), field(3), field(4),
        ),
        _ => pr_info!("op(cmd=0x{:x})\n", op),
    }
}

unsafe extern "C" fn dispatch(stack: *mut c_void, command: *mut c_void) {
    unsafe {
        let op = if command.is_null() { u32::MAX } else { word(command, 0) };
        nv_rs_modeset_op(stack, command);
        if tracing() && !command.is_null() {
            trace(command, op);
        }
    }
}

unsafe extern "C" fn callbacks(value: *const c_void) -> i32 {
    let status = unsafe { nv_rs_modeset_set_callbacks(value) };
    if tracing() {
        unsafe {
            b::_printk(
                c"\x016nvidia_rs_modeset_bridge: set_callbacks(%ps) -> %d\n".as_ptr().cast(),
                value, status,
            );
        }
    }
    status
}

#[no_mangle]
unsafe extern "C" fn nvidia_get_rm_ops(ops: *mut Operations) -> u32 {
    unsafe {
        let status = nv_rs_modeset_get_rm_ops(ops);
        if status == 0 && !ops.is_null() {
            (*ops).enumerate_gpus = Some(enumerate);
            (*ops).open_gpu = Some(open);
            (*ops).close_gpu = Some(close);
            (*ops).op = Some(dispatch);
            (*ops).set_callbacks = Some(callbacks);
        }
        if tracing() {
            pr_info!("nvidia_get_rm_ops -> 0x{:x}\n", status);
        }
        status
    }
}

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
