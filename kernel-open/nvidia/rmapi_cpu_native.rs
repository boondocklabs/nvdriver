// SPDX-License-Identifier: MIT

//! Host CPU facts used by the RM system information ioctl on x86-64 and ARM64.

use core::{ffi::c_void, ptr};
use kernel::bindings as b;

#[cfg(nv_rs_unified)]
type CpuInfo = crate::nv_rs_core::rmapi::client::HostCpuInfo;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct CpuInfo {
    cpu_type: u32,
    capabilities: u32,
    clock_mhz: u32,
    l1_data_cache_kb: u32,
    l2_data_cache_kb: u32,
    data_cache_line_bytes: u32,
    num_logical_cpus: u32,
    num_physical_cpus: u32,
    name: [u8; 52],
    family: u32,
    model: u32,
    stepping: u8,
    cores_on_die: u32,
}

unsafe extern "C" {
    fn nv_rs_rmapi_set_cpu_info(node: *mut c_void, info: *const CpuInfo) -> i32;
}

const _: () = {
    assert!(core::mem::size_of::<CpuInfo>() == 100);
    assert!(core::mem::offset_of!(CpuInfo, name) == 32);
    assert!(core::mem::offset_of!(CpuInfo, cores_on_die) == 96);
};

#[cfg(all(target_arch = "x86_64", CONFIG_SMP))]
fn boot_siblings() -> u32 {
    unsafe {
        // topology_sibling_cpumask(0) is the CPU-zero per-CPU mask.
        let offset = ptr::read_volatile(&raw const b::__per_cpu_offset[0]);
        let slot = (&raw const b::cpu_sibling_map).wrapping_byte_add(offset);
        #[cfg(CONFIG_CPUMASK_OFFSTACK)]
        let mask = ptr::read_volatile(slot);
        #[cfg(not(CONFIG_CPUMASK_OFFSTACK))]
        let mask = slot;
        if mask.is_null() {
            return 1;
        }
        let bits = (&raw const (*mask).bits).cast::<usize>();
        let count = ptr::read_volatile(&raw const b::nr_cpu_ids);
        b::__bitmap_weight(bits, count).max(1)
    }
}

#[cfg(not(CONFIG_SMP))]
fn boot_siblings() -> u32 {
    1
}

#[cfg(target_arch = "x86_64")]
fn read_capabilities(cpu: &b::cpuinfo_x86) -> u32 {
    let features = unsafe { &cpu.__bindgen_anon_3.x86_capability };
    let has = |bit: u32| features[(bit / 32) as usize] & (1 << (bit % 32)) != 0;
    let flags = [
        (b::X86_FEATURE_MMX, 0x0000_0001),
        (b::X86_FEATURE_XMM, 0x0000_0002),
        (b::X86_FEATURE_XMM2, 0x0000_0018),
        (b::X86_FEATURE_CMOV, 0x0000_0800),
        (b::X86_FEATURE_CLFLUSH, 0x0000_1000),
        (b::X86_FEATURE_XMM3, 0x0000_4000),
        (b::X86_FEATURE_HT, 0x0001_0000),
        (b::X86_FEATURE_XMM4_1, 0x0002_0000),
        (b::X86_FEATURE_XMM4_2, 0x0004_0000),
        (b::X86_FEATURE_AVX, 0x0008_0000),
        (b::X86_FEATURE_ERMS, 0x0010_0000),
    ];
    let mut result = if has(b::X86_FEATURE_PAT) || has(b::X86_FEATURE_MTRR) {
        0x20
    } else {
        0
    };
    for (feature, rm_flag) in flags {
        if has(feature) {
            result |= rm_flag;
        }
    }
    result
}

#[cfg(all(target_arch = "aarch64", CONFIG_SMP))]
fn boot_siblings() -> u32 {
    let mask = unsafe { &raw mut b::cpu_topology[0].thread_sibling };
    unsafe { b::cpumask_weight(mask) }.max(1)
}

// The original C node calls this on x86-64.
#[cfg(target_arch = "x86_64")]
#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_probe_cpu_info_x86(state: *mut c_void) {
    unsafe { nv_rs_rmapi_probe_cpu_info(state) };
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_probe_cpu_info(state: *mut c_void) {
    unsafe { nv_rs_rmapi_set_cpu_info(state.cast(), &cpu_info()) };
}

#[cfg(target_arch = "x86_64")]
fn cpu_info() -> CpuInfo {
    let logical =
        unsafe { ptr::read_volatile(&raw const b::__num_online_cpus.counter) }.max(1) as u32;
    let physical = (logical / boot_siblings()).max(1);
    let cpu = unsafe { &*(&raw const b::boot_cpu_data) };
    let identity = unsafe { cpu.__bindgen_anon_1.__bindgen_anon_1 };
    let cpu_type = match u32::from(identity.x86_vendor) {
        b::X86_VENDOR_AMD if identity.x86 >= 0x17 => 0x38, // RYZEN
        b::X86_VENDOR_AMD => 0x36,                         // K10
        b::X86_VENDOR_INTEL => 0x10,                       // CORE2
        _ => 0,
    };
    let tsc_khz = unsafe { ptr::read_volatile(&raw const b::tsc_khz) };
    let clock = if tsc_khz != 0 {
        tsc_khz
    } else {
        unsafe { ptr::read_volatile(&raw const b::cpu_khz) }
    };
    let cache_line = if cpu.x86_clflush_size != 0 {
        u32::from(cpu.x86_clflush_size)
    } else {
        cpu.x86_cache_alignment as u32
    };
    let mut name = [0u8; 52];
    let limit = name.len() - 1;
    for (output, &byte) in name[..limit].iter_mut().zip(cpu.x86_model_id.iter()) {
        if byte == 0 {
            break;
        }
        *output = byte as u8;
    }
    CpuInfo {
        cpu_type,
        capabilities: read_capabilities(cpu),
        clock_mhz: clock / 1000,
        l1_data_cache_kb: 0,
        l2_data_cache_kb: cpu.x86_cache_size,
        data_cache_line_bytes: cache_line,
        num_logical_cpus: logical,
        num_physical_cpus: physical,
        name,
        family: u32::from(identity.x86),
        model: u32::from(identity.x86_model),
        stepping: cpu.x86_stepping,
        cores_on_die: physical,
    }
}

#[cfg(target_arch = "aarch64")]
fn cpu_info() -> CpuInfo {
    let logical =
        unsafe { ptr::read_volatile(&raw const b::__num_online_cpus.counter) }.max(1) as u32;
    let physical = (logical / boot_siblings()).max(1);
    let mut name = [0; 52];
    name[..7].copy_from_slice(b"aarch64");
    CpuInfo {
        cpu_type: 0xA00F_F000, // ARMV8A_GENERIC
        capabilities: 0,
        clock_mhz: 0,
        l1_data_cache_kb: 0,
        l2_data_cache_kb: 0,
        data_cache_line_bytes: unsafe { b::cache_line_size() } as u32,
        num_logical_cpus: logical,
        num_physical_cpus: physical,
        name,
        family: 0,
        model: 0,
        stepping: 0,
        cores_on_die: physical,
    }
}
