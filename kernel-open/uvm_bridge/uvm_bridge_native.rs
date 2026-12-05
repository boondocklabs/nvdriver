// SPDX-License-Identifier: MIT
//! Native stock UVM compatibility module.

use kernel::prelude::*;

#[allow(
    dead_code,
    improper_ctypes,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unreachable_pub,
    unsafe_op_in_unsafe_fn
)]
mod abi {
    use kernel::bindings::pci_dev;
    include!(env!("NV_RS_UVM_BINDINGS"));
}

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

macro_rules! uvm_abi {
    (fn $name:ident($($parameter:ident: $ty:ty),* $(,)?) $(-> $ret:ty)? $body:block) => {
        const _: unsafe extern "C" fn($($ty),*) $(-> $ret)? = abi::$name;
        #[no_mangle]
        unsafe extern "C" fn $name($($parameter: $ty),*) $(-> $ret)? $body
        export_uvm_symbol!($name);
    };
}

fn handle<T>(pointer: *const T) -> u64 {
    pointer.expose_provenance() as u64
}

fn pointer<T>(handle: u64) -> *mut T {
    core::ptr::with_exposed_provenance_mut(handle as usize)
}

static mut DEBUG_TRACE: bool = false;

#[used(compiler)]
#[link_section = "__param"]
static TRACE_PARAMETER: kernel::module_param::KernelParam =
    kernel::module_param::KernelParam::new(kernel::bindings::kernel_param {
        name: c"debug_trace".as_ptr().cast(),
        mod_: &raw mut kernel::bindings::__this_module,
        ops: &raw const kernel::bindings::param_ops_bool,
        perm: 0o644,
        level: -1,
        flags: 0,
        __bindgen_anon_1: kernel::bindings::kernel_param__bindgen_ty_1 {
            arg: (&raw mut DEBUG_TRACE).cast(),
        },
    });

#[used(compiler)]
#[link_section = ".modinfo"]
static TRACE_TYPE: [u8; 26] = *b"parmtype=debug_trace:bool\0";

fn tracing() -> bool {
    unsafe { core::ptr::read_volatile(&raw const DEBUG_TRACE) }
}

macro_rules! trace {
    ($format:literal $(, $value:expr)* $(,)?) => {
        if crate::tracing() {
            ::kernel::pr_info!("uvm_bridge: {}\n", core::format_args!($format $(, $value)*));
        }
    };
}

mod uvm_channel;
mod uvm_gpu;
mod uvm_leaf;
mod uvm_mapping;
mod uvm_memory;

module! {
    type: Bridge,
    name: "nvidia_rs_uvm_bridge",
    description: "nvdriver stock UVM compatibility bridge",
    license: "Dual MIT/GPL",
}

struct Bridge;

impl kernel::Module for Bridge {
    fn init(_: &'static ThisModule) -> Result<Self> {
        uvm_memory::init();
        uvm_gpu::init();
        uvm_channel::init();
        Ok(Self)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        uvm_gpu::stop();
        uvm_channel::drain();
        uvm_memory::drain();
    }
}

// Linux's vma_start_write() is inline. The caller holds the mmap write lock.
#[no_mangle]
unsafe extern "C" fn nv_vma_start_write(_vma: *mut kernel::bindings::vm_area_struct) {
    #[cfg(CONFIG_PER_VMA_LOCK)]
    unsafe {
        let mm = (*_vma).vm_mm;
        if (*_vma).vm_lock_seq != (*mm).__bindgen_anon_1.mm_lock_seq.sequence {
            kernel::bindings::__vma_start_write(
                _vma,
                kernel::bindings::TASK_UNINTERRUPTIBLE as i32,
            );
        }
    }
}

export_uvm_symbol!(nv_vma_start_write);
