// SPDX-License-Identifier: MIT

//! Linux dma-buf export of GPU BAR1 apertures for GPUDirect P2P consumers.

use core::{ffi::c_int, sync::atomic::{AtomicUsize, Ordering}};
use kernel::alloc::flags::GFP_KERNEL;
use kernel::alloc::KBox;
use kernel::bindings;
#[cfg(not(nv_rs_dmabuf_guest))]
#[path = "dmabuf_vram_native.rs"]
#[cfg(not(nv_rs_dmabuf_guest))]
pub(crate) mod vram;

#[used(compiler)]
#[link_section = ".modinfo"]
static DMA_BUF_NAMESPACE: [u8; 18] = *b"import_ns=DMA_BUF\0";

// Include revoked dma-bufs until the last importer/file reference goes away.
// Suspend may inspect this while holding RM, without taking the registry lock.
static LIVE_EXPORTS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn any_live() -> bool {
    LIVE_EXPORTS.load(Ordering::Acquire) != 0
}

fn exported() {
    LIVE_EXPORTS.fetch_add(1, Ordering::Release);
}

fn released() {
    LIVE_EXPORTS.fetch_sub(1, Ordering::Release);
}

struct DmaBufPriv {
    pdev: *mut bindings::pci_dev,
    bar1_phys: bindings::phys_addr_t,
    size: u64,
}

#[repr(transparent)]
struct SharedOps(bindings::dma_buf_ops);

// The callback table is immutable after linking.
unsafe impl Sync for SharedOps {}

static OPS: SharedOps = SharedOps(bindings::dma_buf_ops {
    attach: Some(attach),
    detach: Some(detach),
    pin: None,
    unpin: None,
    map_dma_buf: Some(map),
    unmap_dma_buf: Some(unmap),
    release: Some(release),
    begin_cpu_access: None,
    end_cpu_access: None,
    mmap: None,
    vmap: None,
    vunmap: None,
});

fn err_ptr<T>(error: c_int) -> *mut T {
    (error as isize as usize) as *mut T
}

fn is_err<T>(pointer: *mut T) -> bool {
    (pointer as usize) >= usize::MAX - 4094
}

unsafe extern "C" fn attach(
    _dmabuf: *mut bindings::dma_buf,
    attachment: *mut bindings::dma_buf_attachment,
) -> c_int {
    if attachment.is_null() || unsafe { (*attachment).dev.is_null() } {
        return -(bindings::EINVAL as c_int);
    }
    0
}

unsafe extern "C" fn detach(
    _dmabuf: *mut bindings::dma_buf,
    _attachment: *mut bindings::dma_buf_attachment,
) {
}

unsafe extern "C" fn map(
    attachment: *mut bindings::dma_buf_attachment,
    direction: bindings::dma_data_direction,
) -> *mut bindings::sg_table {
    let priv_ptr = if attachment.is_null() {
        core::ptr::null_mut()
    } else {
        // SAFETY: The DMA core supplies a valid attachment and dma-buf.
        unsafe { (*(*attachment).dmabuf).priv_.cast::<DmaBufPriv>() }
    };
    if priv_ptr.is_null()
        || unsafe { (*priv_ptr).pdev.is_null() }
        || !unsafe { bindings::pci_device_is_present((*priv_ptr).pdev) }
    {
        return err_ptr(-(bindings::ENODEV as c_int));
    }
    let mut table = match KBox::new(bindings::sg_table::default(), GFP_KERNEL) {
        Ok(table) => table,
        Err(_) => return err_ptr(-(bindings::ENOMEM as c_int)),
    };
    // SAFETY: The DMA API initializes the table or returns an error.
    let result = unsafe { bindings::sg_alloc_table(&raw mut *table, 1, bindings::GFP_KERNEL) };
    if result != 0 {
        return err_ptr(result);
    }
    // SAFETY: The DMA core supplies a live importer device and the export
    // private state holds the BAR1 physical address and size.
    let dma_addr = unsafe {
        bindings::dma_map_resource(
            (*attachment).dev,
            (*priv_ptr).bar1_phys,
            (*priv_ptr).size as usize,
            direction,
            bindings::DMA_ATTR_SKIP_CPU_SYNC as _,
        )
    };
    if dma_addr == !0 {
        // SAFETY: sg_alloc_table succeeded above.
        unsafe { bindings::sg_free_table(&raw mut *table) };
        return err_ptr(-(bindings::EIO as c_int));
    }
    // SAFETY: sg_alloc_table allocated exactly one scatterlist entry.
    unsafe {
        (*table.sgl).dma_address = dma_addr;
        (*table.sgl).dma_length = (*priv_ptr).size as u32;
    }
    table.nents = 1;
    KBox::into_raw(table)
}

unsafe extern "C" fn unmap(
    attachment: *mut bindings::dma_buf_attachment,
    table: *mut bindings::sg_table,
    direction: bindings::dma_data_direction,
) {
    if attachment.is_null() || table.is_null() || unsafe { (*table).sgl.is_null() } {
        return;
    }
    // SAFETY: map returned a DMA mapping for this importer device and table.
    unsafe {
        bindings::dma_unmap_resource(
            (*attachment).dev,
            (*(*table).sgl).dma_address,
            (*(*table).sgl).dma_length as usize,
            direction,
            bindings::DMA_ATTR_SKIP_CPU_SYNC as _,
        );
        bindings::sg_free_table(table);
        drop(KBox::from_raw(table));
    }
}

unsafe extern "C" fn release(dmabuf: *mut bindings::dma_buf) {
    // SAFETY: The DMA core only calls release for a live dma-buf.
    let priv_ptr = unsafe { (*dmabuf).priv_.cast::<DmaBufPriv>() };
    if !priv_ptr.is_null() {
        // SAFETY: A successful export transferred this private KBox and PCI ref.
        unsafe {
            let private = KBox::from_raw(priv_ptr);
            bindings::pci_dev_put(private.pdev);
        }
        released();
    }
}

/// Export a BAR1 range as a Linux dma-buf.
///
/// # Safety
/// `pdev` must be null or a live PCI device for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_dmabuf_export_bar1(
    pdev: *mut bindings::pci_dev,
    bar1_offset: u64,
    size: u64,
) -> *mut bindings::dma_buf {
    let page_mask = bindings::PAGE_SIZE as u64 - 1;
    if pdev.is_null() || size == 0 || (size | bar1_offset) & page_mask != 0 {
        return err_ptr(-(bindings::EINVAL as c_int));
    }
    // A raw BAR offset has no RM object to keep its backing resident.
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu), not(nv_rs_dmabuf_guest)))]
    if crate::rmapi_ioctl_native::rmapi_pages::eviction_enabled() {
        return err_ptr(-(bindings::EOPNOTSUPP as c_int));
    }
    // SAFETY: The caller supplies a live PCI device.
    let bar1 = unsafe { &(*pdev).resource[crate::pci_adapter_native::GpuBar::Video.resource_index(pdev)] };
    let bar1_start = bar1.start as u64;
    let bar1_len = if bar1.end == 0 {
        0
    } else {
        (bar1.end as u64).wrapping_sub(bar1_start).wrapping_add(1)
    };
    if bar1_start == 0 || bar1_offset >= bar1_len || size > bar1_len - bar1_offset {
        return err_ptr(-(bindings::ERANGE as c_int));
    }
    if size > u32::MAX as u64 {
        return err_ptr(-(bindings::E2BIG as c_int));
    }
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu), not(nv_rs_dmabuf_guest)))]
    return unsafe { vram::export_raw(pdev, bar1_start, bar1_offset, size) };

    #[cfg(any(not(nv_rs_unified), nv_rs_rmapi_edu, nv_rs_dmabuf_guest))]
    {
    let private = match KBox::new(
        DmaBufPriv {
            pdev: core::ptr::null_mut(),
            bar1_phys: bar1_start.wrapping_add(bar1_offset),
            size,
        },
        GFP_KERNEL,
    ) {
        Ok(private) => private,
        Err(_) => return err_ptr(-(bindings::ENOMEM as c_int)),
    };
    // SAFETY: The caller supplies a live PCI device and export retains a ref.
    let held = unsafe { bindings::pci_dev_get(pdev) };
    let mut private = private;
    private.pdev = held;
    let raw_private = KBox::into_raw(private);
    let info = bindings::dma_buf_export_info {
        exp_name: b"nvidia_rs\0".as_ptr().cast(),
        // SAFETY: This module owns the callbacks for the dma-buf lifetime.
        owner: &raw mut bindings::__this_module,
        ops: &raw const OPS.0,
        size: size as usize,
        flags: (bindings::O_RDWR | bindings::O_CLOEXEC) as c_int,
        resv: core::ptr::null_mut(),
        priv_: raw_private.cast(),
    };
    // SAFETY: The export info and callback table remain valid for this call
    // and the callback table remains valid while the module is pinned.
    let dmabuf = unsafe { bindings::dma_buf_export(&info) };
    if is_err(dmabuf) {
        // SAFETY: Export failed, so ownership of the private state remains here.
        unsafe {
            bindings::pci_dev_put(held);
            drop(KBox::from_raw(raw_private));
        }
    } else {
        exported();
    }
    dmabuf
    }
}

/// Export a BAR1 range directly as a userspace dma-buf file descriptor.
///
/// # Safety
/// `pdev` must be null or a live PCI device for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_dmabuf_export_bar1_fd(
    pdev: *mut bindings::pci_dev,
    bar1_offset: u64,
    size: u64,
) -> c_int {
    let dmabuf = unsafe { nv_rs_dmabuf_export_bar1(pdev, bar1_offset, size) };
    if is_err(dmabuf) {
        return dmabuf as isize as c_int;
    }
    // SAFETY: A successful export returned a live dma-buf reference.
    let fd =
        unsafe { bindings::dma_buf_fd(dmabuf, (bindings::O_RDWR | bindings::O_CLOEXEC) as c_int) };
    if fd < 0 {
        // SAFETY: Ownership did not transfer to a file descriptor.
        unsafe { bindings::dma_buf_put(dmabuf) };
    }
    fd
}

macro_rules! export_dmabuf_symbol {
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

export_dmabuf_symbol!(nv_rs_dmabuf_export_bar1);
export_dmabuf_symbol!(nv_rs_dmabuf_export_bar1_fd);
