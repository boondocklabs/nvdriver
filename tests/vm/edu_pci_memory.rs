// SPDX-License-Identifier: MIT

//! Probe-time ROM, UVM, modeset DMA and BAR1 export tests on QEMU EDU.

use core::{ffi::c_void, ptr, slice};
use kernel::{bindings as b, error::from_err_ptr};

#[repr(C)]
#[derive(Default)]
struct ModesetDma {
    cpu: *mut c_void,
    dma: u64,
    size: u64,
    handle: *mut c_void,
}

#[repr(C)]
struct P2pPage {
    physical_address: u64,
    registers_volatile: u32,
}

#[repr(C)]
struct P2pTable {
    version: u32,
    page_size: u32,
    entries: u32,
    pages: *mut *mut P2pPage,
}

unsafe extern "C" {
    fn nv_rs_rom_acpi_read(
        pci: *mut c_void,
        offset: u32,
        len: u32,
        data: *mut c_void,
        status: *mut u32,
    ) -> i32;
    fn nv_rs_uvm_alloc_pt_page_for_dev(
        dev: *mut c_void,
        dma: *mut u64,
        cpu: *mut *mut c_void,
        coherent: *mut bool,
    ) -> i32;
    fn nv_rs_uvm_free_pt_page_for_dev(dev: *mut c_void, cpu: *mut c_void, dma: u64, coherent: bool);
    fn nv_rs_uvm_alloc_fault_ring(
        gpu: u32,
        dma: *mut u64,
        cpu: *mut *mut c_void,
        dev: *mut *mut c_void,
        entries: *mut u32,
    ) -> i32;
    fn nv_rs_uvm_free_fault_ring(dev: *mut c_void, cpu: *mut c_void, dma: u64);
    fn nv_rs_uvm_kvzalloc(size: usize) -> *mut c_void;
    fn nv_rs_uvm_kvfree(cpu: *mut c_void);
    fn vm_edu_linear_physical(cpu: *mut c_void) -> usize;
    fn nv_rs_modeset_dma_alloc(gpu: u32, size: u64, out: *mut ModesetDma) -> i32;
    fn nv_rs_modeset_dma_free(buf: *mut ModesetDma);
    fn nv_rs_p2p_get_pages(
        dev: *mut b::pci_dev,
        offset: u64,
        size: u64,
        out: *mut *mut P2pTable,
    ) -> i32;
    fn nv_rs_p2p_put_pages(table: *mut P2pTable) -> i32;
    fn nv_rs_p2p_free_page_table(table: *mut P2pTable) -> i32;
    fn nv_rs_dmabuf_export_bar1(dev: *mut b::pci_dev, offset: u64, size: u64) -> *mut b::dma_buf;
}

const EINVAL: i32 = -(b::EINVAL as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ERANGE: i32 = -(b::ERANGE as i32);

macro_rules! check {
    ($checks:ident, $condition:expr) => {
        assert!($condition, "NV_RS_VM_FAIL {}", stringify!($condition));
        $checks += 1;
    };
}

// The caller has established a live CPU mapping of at least len bytes.
unsafe fn zeroed(cpu: *mut c_void, len: usize) -> bool {
    unsafe { slice::from_raw_parts(cpu.cast::<u8>(), len) }
        .iter()
        .all(|&byte| byte == 0)
}

unsafe fn rom_checks(pci: *mut c_void, rom_status: u32) -> u32 {
    let mut checks = 0;
    let mut status = 0xcafe;
    let mut byte = 0x5a_u8;
    let byte_ptr = (&raw mut byte).cast();
    // These calls exercise both the output validation and the live EDU lease.
    unsafe {
        check!(
            checks,
            nv_rs_rom_acpi_read(pci, 0, 1, byte_ptr, ptr::null_mut()) == EINVAL
        );
        check!(
            checks,
            nv_rs_rom_acpi_read(ptr::null_mut(), 0, 1, ptr::null_mut(), &mut status) == 0
                && status == 0x3d
        );
        check!(
            checks,
            nv_rs_rom_acpi_read(ptr::null_mut(), 0, 4097, byte_ptr, &mut status) == 0
                && status == 0x1f
        );
        check!(
            checks,
            nv_rs_rom_acpi_read(ptr::null_mut(), 0, 1, byte_ptr, &mut status) == ENODEV
                && status == 0x1f
        );
        check!(
            checks,
            nv_rs_rom_acpi_read(pci, 0, 1, byte_ptr, &mut status) == 0
                && byte == 0x5a
                && status == rom_status
        );
    }
    checks
}

unsafe fn uvm_checks(device: *mut b::device) -> u32 {
    let mut checks = 0;
    let mut cpu = ptr::null_mut();
    let mut dev = ptr::null_mut();
    let mut dma = 0;
    let mut coherent = false;
    let mut entries = 0;
    // The probe owns the PCI reference. Each allocation is released with the
    // device and DMA address returned by its own allocator.
    unsafe {
        check!(
            checks,
            nv_rs_uvm_alloc_pt_page_for_dev(device.cast(), ptr::null_mut(), &mut cpu, &mut coherent)
                == EINVAL
        );
        check!(
            checks,
            nv_rs_uvm_alloc_pt_page_for_dev(device.cast(), &mut dma, &mut cpu, &mut coherent) == 0
        );
        check!(checks, !cpu.is_null() && zeroed(cpu, b::PAGE_SIZE));
        nv_rs_uvm_free_pt_page_for_dev(device.cast(), cpu, dma, coherent);

        check!(
            checks,
            nv_rs_uvm_alloc_fault_ring(u32::MAX, ptr::null_mut(), &mut cpu, &mut dev, &mut entries)
                == EINVAL
        );
        check!(
            checks,
            nv_rs_uvm_alloc_fault_ring(u32::MAX, &mut dma, &mut cpu, &mut dev, &mut entries) == 0
        );
        check!(
            checks,
            !cpu.is_null() && dev.is_null() && entries as usize == 4 * b::PAGE_SIZE / 32
        );
        check!(
            checks,
            dma == vm_edu_linear_physical(cpu) as u64 && zeroed(cpu, 4 * b::PAGE_SIZE)
        );
        nv_rs_uvm_free_fault_ring(dev, cpu, dma);

        let empty = nv_rs_uvm_kvzalloc(0);
        check!(checks, empty.addr() == 16); // Linux ZERO_SIZE_PTR.
        nv_rs_uvm_kvfree(empty);
    }
    checks
}

unsafe fn p2p_checks(pdev: *mut b::pci_dev) -> u32 {
    let mut checks = 0;
    let mut table = ptr::null_mut();
    // The caller has installed a temporary BAR1 range on an exclusively
    // controlled EDU device. The table and its entries remain live until put.
    unsafe {
        check!(
            checks,
            nv_rs_p2p_get_pages(ptr::null_mut(), 0, 0x10000, &mut table) == EINVAL
        );
        check!(
            checks,
            nv_rs_p2p_get_pages(pdev, 0, 1, &mut table) == EINVAL
        );
        check!(
            checks,
            nv_rs_p2p_get_pages(pdev, 0x100000, 0x10000, &mut table) == ERANGE
        );
        check!(
            checks,
            nv_rs_p2p_get_pages(pdev, 0x10000, 0x20000, &mut table) == 0
        );
        assert!(!table.is_null());
        let table_ref = &*table;
        check!(
            checks,
            table_ref.version == 0x10000
                && table_ref.page_size == 0x10000
                && table_ref.entries == 2
        );
        let pages = table_ref.pages;
        check!(
            checks,
            !pages.is_null() && !(*pages).is_null() && !(*pages.add(1)).is_null()
        );
        check!(
            checks,
            (**pages).physical_address == 0x100010000
                && (**pages.add(1)).physical_address == 0x100020000
        );
        check!(checks, nv_rs_p2p_put_pages(table) == 0);
        check!(checks, nv_rs_p2p_free_page_table(ptr::null_mut()) == EINVAL);
    }
    checks
}

unsafe fn bar1_checks(pdev: *mut b::pci_dev, device: *mut b::device) -> u32 {
    let mut checks = 0;
    // Only the EDU probe holds this fixture device. Restore its BAR before
    // returning, after releasing all exports, attachments and mappings.
    unsafe {
        let bar1 = &raw mut (*pdev).resource[1];
        let (start, end) = ((*bar1).start, (*bar1).end);
        (*bar1).start = 0x100000000;
        (*bar1).end = 0x1000fffff;

        checks += p2p_checks(pdev);
        let export = nv_rs_dmabuf_export_bar1(pdev, 1, 0x1000);
        check!(
            checks,
            from_err_ptr(export).is_err_and(|error| error.to_errno() == EINVAL)
        );
        let export = nv_rs_dmabuf_export_bar1(pdev, 0x100000, 0x1000);
        check!(
            checks,
            from_err_ptr(export).is_err_and(|error| error.to_errno() == ERANGE)
        );
        let export = from_err_ptr(nv_rs_dmabuf_export_bar1(pdev, 0x10000, 0x20000));
        check!(checks, export.is_ok_and(|buf| !buf.is_null()));
        let buf = export.unwrap();
        check!(checks, (*buf).size == 0x20000);
        b::dma_buf_put(buf);

        (*bar1).start = (*pdev).resource[0].start;
        (*bar1).end = (*bar1).start + 0xfffff;
        let export = from_err_ptr(nv_rs_dmabuf_export_bar1(pdev, 0, 0x1000));
        check!(checks, export.is_ok_and(|buf| !buf.is_null()));
        let buf = export.unwrap();
        let attachment = from_err_ptr(b::dma_buf_attach(buf, device));
        check!(checks, attachment.is_ok_and(|ptr| !ptr.is_null()));
        let attachment = attachment.unwrap();
        let direction = b::dma_data_direction::DMA_BIDIRECTIONAL;
        let mapping = from_err_ptr(b::dma_buf_map_attachment(attachment, direction));
        check!(checks, mapping.is_ok_and(|ptr| !ptr.is_null()));
        let mapping = mapping.unwrap();
        let sg = (*mapping).sgl;
        check!(
            checks,
            (*mapping).nents == 1 && !sg.is_null() && dma_length(sg) == 0x1000
        );
        b::dma_buf_unmap_attachment(attachment, mapping, direction);
        b::dma_buf_detach(buf, attachment);
        b::dma_buf_put(buf);
        (*bar1).start = start;
        (*bar1).end = end;
    }
    checks
}

unsafe fn dma_length(sg: *mut b::scatterlist) -> u32 {
    #[cfg(CONFIG_NEED_SG_DMA_LENGTH)]
    unsafe {
        (*sg).dma_length
    }
    #[cfg(not(CONFIG_NEED_SG_DMA_LENGTH))]
    unsafe {
        (*sg).length
    }
}

/// Runs only from the synchronous EDU PCI probe with a live lease.
#[no_mangle]
unsafe extern "C" fn vm_edu_pci_memory_checks(
    pdev: *mut b::pci_dev,
    pci: *mut c_void,
    rom_status: u32,
) -> u32 {
    // The probe owns and keeps the PCI device and PCI adapter alive, and no
    // other driver uses this EDU device during synthetic BAR testing.
    unsafe {
        let device = &raw mut (*pdev).dev;
        let mut checks = rom_checks(pci, rom_status) + uvm_checks(device);
        let mut kms = ModesetDma::default();
        check!(checks, nv_rs_modeset_dma_alloc(1, 0, &mut kms) == EINVAL);
        check!(
            checks,
            nv_rs_modeset_dma_alloc(1, (64 << 20) + 1, &mut kms) == EINVAL
        );
        check!(checks, nv_rs_modeset_dma_alloc(1, 4097, &mut kms) == 0);
        check!(checks, !kms.cpu.is_null() && !kms.handle.is_null());
        check!(checks, kms.size == 8192);
        check!(checks, zeroed(kms.cpu, kms.size as usize));
        nv_rs_modeset_dma_free(&mut kms);
        checks += bar1_checks(pdev, device);
        check!(
            checks,
            kms.cpu.is_null() && kms.handle.is_null() && kms.dma == 0 && kms.size == 0
        );
        nv_rs_modeset_dma_free(&mut kms);
        checks
    }
}
