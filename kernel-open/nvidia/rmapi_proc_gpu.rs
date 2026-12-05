// SPDX-License-Identifier: MIT

//! Read-only per-GPU procfs information.

use core::{ffi::{c_void, CStr}, sync::atomic::Ordering};
use kernel::{bindings as b, ffi::c_char};

use super::{rmapi_device_state::DeviceLock, GpuNode, NodeLock};

#[allow(improper_ctypes)]
unsafe extern "C" {
    fn __seq_puts(file: *mut b::seq_file, text: *const c_char);
    fn nv_rs_rmapi_gpu_uuid(state: *mut c_void, gpu: u32, uuid: *mut u8) -> i32;
    fn nv_rs_runtime_engines() -> bool;
    fn nv_rs_live_pci_irq() -> bool;
    fn nv_rs_dyn_bar1_p2p() -> bool;
    fn nv_rs_unlock_ada_tensor() -> bool;
    fn nv_rs_disable_ecc() -> bool;
    fn nv_rs_unpriv_profiling() -> bool;
    fn nv_rs_idle_pstate() -> bool;
    fn nv_rs_idle_pstate_delay_s() -> u32;
    fn nv_rs_idle_pstate_gpc_khz() -> u32;
}

struct Snapshot {
    vendor: u32,
    device: u32,
    subvendor: u32,
    subdevice: u32,
    irq: u32,
    pcie: bool,
    present: bool,
    gpu_id: u32,
    boot0: u32,
    minor: i32,
    dma_mask: u64,
    rate: i32,
    bdf: [core::ffi::c_char; 32],
}

impl Snapshot {
    unsafe fn read(node: *mut GpuNode) -> Self {
        let mut snapshot = Self {
            vendor: 0, device: 0, subvendor: 0, subdevice: 0, irq: 0, pcie: true, present: false,
            gpu_id: 0, boot0: 0, minor: -1, dma_mask: 0, rate: 0, bdf: [0; 32],
        };
        if node.is_null() {
            return snapshot;
        }
        let _device = DeviceLock::lock();
        unsafe {
            let pdev = (*node).pdev;
            if (*node).live && !pdev.is_null() {
                snapshot.vendor = u32::from((*pdev).vendor);
                snapshot.device = u32::from((*pdev).device);
                snapshot.subvendor = u32::from((*pdev).subsystem_vendor);
                snapshot.subdevice = u32::from((*pdev).subsystem_device);
                snapshot.irq = (*pdev).irq;
                snapshot.dma_mask = (*pdev).dma_mask;
                snapshot.pcie = (*pdev).pcie_cap != 0;
                snapshot.present = true;
            }
            snapshot.gpu_id = (*node).gpu_id;
            snapshot.boot0 = (*node).boot0;
            snapshot.minor = (*node).minor_index;
            snapshot.rate = (*node).tensor_fp32_rate.load(Ordering::Relaxed);
            snapshot.bdf = (*node).bdf;
        }
        snapshot
    }

    fn uuid(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        let real_uuid = {
            let lock = NodeLock::uninterruptible();
            !lock.state().is_null() && unsafe {
                nv_rs_rmapi_gpu_uuid(lock.state(), self.gpu_id, bytes.as_mut_ptr()) == 1
            }
        };
        if !real_uuid {
            let words = [
                ((self.device << 16) | self.vendor) ^ 0x56313030,
                ((self.subdevice << 16) | self.subvendor) ^ self.boot0,
                self.gpu_id ^ 0x4e565253,
                self.boot0.rotate_left(13) ^ self.gpu_id.rotate_right(5),
            ];
            for (chunk, word) in bytes.chunks_exact_mut(4).zip(words) {
                chunk.copy_from_slice(&word.to_le_bytes());
            }
        }
        bytes
    }
}

fn text(text: &CStr) -> *const c_char {
    text.as_ptr().cast()
}

unsafe fn print_uuid(file: *mut b::seq_file, uuid: [u8; 16]) {
    let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = uuid.map(u32::from);
    unsafe {
        b::seq_printf(
            file,
            text(c"GPU UUID: \t GPU-%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\n"),
            a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p,
        );
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_proc_gpu_info_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    unsafe {
        let node = (*file).private.cast::<GpuNode>();
        let data = Snapshot::read(node);
        b::seq_printf(file, text(c"Model: \t\t NVIDIA GPU (0x%04x)\n"), data.device);
        b::seq_printf(file, text(c"IRQ:   \t\t %u\n"), data.irq);
        if data.present {
            print_uuid(file, data.uuid());
        } else {
            __seq_puts(file, text(c"GPU UUID: \t GPU-????????-????-????-????-????????????\n"));
        }
        __seq_puts(file, text(c"Video BIOS: \t ??.??.??.??.??\n"));
        let bus = if data.pcie { c"PCIe" } else { c"PCI" };
        b::seq_printf(file, text(c"Bus Type: \t %s\n"), text(bus));
        b::seq_printf(file, text(c"DMA Size: \t %u bits\n"), data.dma_mask.count_ones());
        b::seq_printf(file, text(c"DMA Mask: \t 0x%llx\n"), data.dma_mask);
        let location = if node.is_null() { text(c"unknown") } else { data.bdf.as_ptr().cast() };
        b::seq_printf(file, text(c"Bus Location: \t %s\n"), location);
        b::seq_printf(file, text(c"Device Minor: \t %d\n"), data.minor);
        __seq_puts(file, text(c"GPU Excluded:\t No\n"));
        let irq = if nv_rs_live_pci_irq() { c"Enabled" } else { c"Disabled" };
        b::seq_printf(file, text(c"Live PCI IRQ: \t %s\n"), text(irq));
        let rate = match data.rate {
            1 => c"half",
            2 => c"full",
            _ => c"unknown",
        };
        b::seq_printf(file, text(c"Tensor FP32-Acc Rate: \t %s\n"), text(rate));
    }
    0
}

#[no_mangle]
unsafe extern "C" fn nv_rs_proc_gpu_power_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    unsafe {
        let node = (*file).private.cast::<GpuNode>();
        let (mode, transitions, idle_seconds, cap_mw) = if node.is_null() {
            (0, 0, 0, 0)
        } else {
            (
                (*node).idle_pstate_mode.load(Ordering::Relaxed),
                (*node).idle_pstate_transitions.load(Ordering::Relaxed),
                (*node).idle_pstate_total_secs.load(Ordering::Relaxed),
                (*node).power_cap_mw.load(Ordering::Relaxed),
            )
        };
        let governor = if !nv_rs_idle_pstate() {
            c"disabled"
        } else if mode == 1 {
            c"low-power"
        } else {
            c"active"
        };
        __seq_puts(file, text(c"Runtime D3 status:          Not supported\nVideo Memory:               Active\n"));
        b::seq_printf(file, text(c"Idle P-State Governor:      %s\n"), text(governor));
        b::seq_printf(file, text(c"Idle P-State Transitions:   %lld\n"), transitions);
        b::seq_printf(file, text(c"Idle P-State Total Seconds: %lld\n"), idle_seconds);
        if cap_mw > 0 {
            let milliwatts = cap_mw as u64;
            b::seq_printf(file, text(c"Power Limit Override:       %llu.%03llu W (%lld mW)\n\n"),
                milliwatts / 1000, milliwatts % 1000, cap_mw);
        } else {
            __seq_puts(file, text(c"Power Limit Override:       Default\n\n"));
        }
        __seq_puts(file, text(c"GPU Hardware Support:\n Video Memory Self Refresh: Supported\n Video Memory Off:          Supported\n"));
    }
    0
}

#[no_mangle]
unsafe extern "C" fn nv_rs_proc_gpu_registry_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    unsafe {
        b::seq_printf(
            file,
            text(c"RuntimeEngines=%u\nLivePciIrq=%u\nDynBar1P2P=%u\nUnlockAdaTensor=%u\nDisableEcc=%u\nUnprivProfiling=%u\nIdlePstate=%u\nIdlePstateDelayS=%u\nIdlePstateGpcKhz=%u\n"),
            u32::from(nv_rs_runtime_engines()), u32::from(nv_rs_live_pci_irq()),
            u32::from(nv_rs_dyn_bar1_p2p()), u32::from(nv_rs_unlock_ada_tensor()),
            u32::from(nv_rs_disable_ecc()), u32::from(nv_rs_unpriv_profiling()),
            u32::from(nv_rs_idle_pstate()), nv_rs_idle_pstate_delay_s(), nv_rs_idle_pstate_gpc_khz(),
        );
    }
    0
}
