// SPDX-License-Identifier: MIT

//! Revocable BAR1 exports that retain the backing RM memory objects.

#[cfg(nv_rs_unified)]
use crate::dmabuf_vram_abi as abi;
#[cfg(not(nv_rs_unified))]
#[path = "dmabuf_vram_abi.rs"]
mod abi;

use self::abi::{Batch, Extent, Pin as MemoryPin, Removal, Table, MAX_EXTENTS, MAX_OBJECTS};
use super::{err_ptr, is_err, SharedOps};
use core::{pin::Pin, ptr, slice};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b, static_lock_class,
    types::Opaque,
};

const EINVAL: i32 = -(b::EINVAL as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const EPERM: i32 = -(b::EPERM as i32);
const EIO: i32 = -(b::EIO as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);
const PAGE_MASK: u64 = b::PAGE_SIZE as u64 - 1;
const SEGMENT_LIMIT: u64 = 1 << 30;
const CPU_UNBOUND: i32 = b::wq_misc_consts_WORK_CPU_UNBOUND as i32;
const DMA_ATTR: u64 = b::DMA_ATTR_SKIP_CPU_SYNC as u64;

#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_rmapi_node_lock();
    fn nv_rs_rmapi_node_unlock();
}

#[cfg(any(not(nv_rs_unified), nv_rs_edu_guest))]
unsafe extern "C" {
    fn nv_rs_rmapi_dmabuf_unpin(node: *mut core::ffi::c_void, pin: *const MemoryPin);
    static mut nv_rs_rmapi_state: *mut core::ffi::c_void;
}

#[cfg(nv_rs_unified)]
#[path = "dmabuf_suspend.rs"]
mod suspend;
#[cfg(nv_rs_unified)]
pub(crate) use suspend::*;

#[derive(Clone, Copy)]
struct Gem {
    owner: *mut b::module,
    object: *mut core::ffi::c_void,
    reservation: *mut b::dma_resv,
    release: unsafe fn(*mut core::ffi::c_void),
    flags: i32,
}

struct Export {
    sequence: u64,
    gem: Option<Gem>,
    next: *mut Export,
    dmabuf: *mut b::dma_buf,
    device: *mut b::pci_dev,
    owner: u64,
    client: u32,
    gpu: u32,
    total_objects: usize,
    total_size: u64,
    filled_size: u64,
    allow_mmap: bool,
    #[cfg(nv_rs_unified)]
    power: Option<crate::pci_adapter_native::rtd3::Hold>,
    revoked: bool,
    peer_mapped: bool,
    maps: usize,
    vmas: usize,
    deferred: bool,
    placement: Option<Placement>,
    extents: Table<Extent>,
    pins: Table<MemoryPin>,
}

/// A translation is held by importer maps and CPU VMAs together. It is
/// created and dropped under the RM node lock, including on partial failure.
struct Placement {
    gpu: u32,
    cookie: u64,
    extents: Table<Extent>,
}

impl Drop for Placement {
    fn drop(&mut self) {
        #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
        crate::rmapi_node::bar1_dynamic_unmap(self.gpu, self.cookie);
    }
}

#[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
fn place(entry: &Export) -> Result<Placement, i32> {
    use crate::nv_rs_core::rmapi::status;
    let device = entry.device;
    if !unsafe { b::pci_device_is_present(device) } {
        return Err(ENODEV);
    }
    let bar = unsafe { &(*device).resource[crate::pci_adapter_native::GpuBar::Video.resource_index(device)] };
    let base = bar.start as u64;
    let length = (bar.end as u64).checked_sub(base)
        .and_then(|n| n.checked_add(1)).filter(|_| base != 0).ok_or(ENODEV)?;
    let mut ranges = crate::kernel_vec::AutoKernelVec::new();
    let cookie = crate::rmapi_node::place_dmabuf(
        entry.gpu,
        entry.extents.iter().map(|e| (e.physical, e.size)),
        MAX_EXTENTS as u32,
        &mut ranges.0,
    ).map_err(|err| match err {
        status::NO_MEMORY => ENOMEM,
        status::INSUFFICIENT_RESOURCES => -(b::ENOSPC as i32),
        status::NOT_SUPPORTED => ENODEV,
        _ => EIO,
    })?;
    let mut placement = Placement { gpu: entry.gpu, cookie, extents: Table::new() };
    placement.extents.reserve(ranges.0.len()).map_err(|_| ENOMEM)?;
    for range in ranges.0.as_slice() {
        let offset = range.bar1_offset;
        if offset >= length || range.size > length - offset {
            return Err(EIO);
        }
        placement.extents.push_within_capacity(Extent {
            physical: base.checked_add(offset).ok_or(EIO)?,
            size: range.size,
        }).map_err(|_| ENOMEM)?;
    }
    if batch_size(placement.extents.as_slice(), entry.total_size) != Some(entry.total_size) {
        return Err(EIO);
    }
    Ok(placement)
}

impl Export {
    fn ensure_placed(&mut self) -> Result<(), i32> {
        if self.deferred && self.placement.is_none() {
            #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
            { self.placement = Some(place(self)?); }
            #[cfg(not(all(nv_rs_unified, not(nv_rs_edu_guest))))]
            return Err(EOPNOTSUPP);
        }
        Ok(())
    }

    fn mapped_extents(&self) -> &[Extent] {
        match &self.placement {
            Some(p) => p.extents.as_slice(),
            None if self.deferred => &[],
            None => self.extents.as_slice(),
        }
    }

    fn release_idle(&mut self) {
        if self.maps == 0 && self.vmas == 0 {
            self.placement = None;
        }
    }

    fn complete(&self) -> bool {
        self.filled_size == self.total_size && self.pins.len() == self.total_objects
    }

    fn unavailable(&self, cpu: bool) -> bool {
        #[cfg(nv_rs_unified)]
        return self.revoked || suspend::unavailable(self, cpu)
            // GEM self-import and CPU faults also need a live PCI device.
            // SAFETY: the PCI reference is retained until Export::drop.
            || (self.gem.is_some() && !unsafe { b::pci_device_is_present(self.device) });
        #[cfg(not(nv_rs_unified))]
        { let _ = cpu; self.revoked }
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        unsafe { b::pci_dev_put(self.device) };
    }
}

struct Registry {
    live: *mut Export,
    deferred: *mut Export,
    revoked: *mut Export,
    removing: *mut Removal,
}

// The registry mutex serializes its intrusive lists and export state.
unsafe impl Send for Registry {}

kernel::sync::global_lock! {
    unsafe(uninit) static REGISTRY: Mutex<Registry> = Registry {
        live: ptr::null_mut(),
        deferred: ptr::null_mut(),
        revoked: ptr::null_mut(),
        removing: ptr::null_mut(),
    };
}

kernel::sync::global_lock! {
    unsafe(uninit) static REVOKING: Mutex<()> = ();
}

static mut UNPIN_WORK: Opaque<b::work_struct> = Opaque::uninit();

fn work() -> *mut b::work_struct {
    Opaque::cast_into(&raw const UNPIN_WORK)
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_vram_export_init() {
    unsafe {
        REGISTRY.init();
        REVOKING.init();
        #[cfg(nv_rs_unified)]
        suspend::init();
        b::init_work_with_key(
            work(),
            Some(unpin_work),
            false,
            c"nv_rs_vram_export_unpin".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_vram_export_flush() {
    #[cfg(nv_rs_unified)]
    suspend::flush();
    flush_unpins();
}

fn flush_unpins() {
    unsafe { b::flush_work(work()) };
}

unsafe fn unlink(head: &mut *mut Export, export: *mut Export) {
    let mut link = ptr::from_mut(head);
    unsafe {
        while !link.read().is_null() {
            let entry = link.read();
            if entry == export {
                link.write((*entry).next);
                (*entry).next = ptr::null_mut();
                break;
            }
            link = &raw mut (*entry).next;
        }
    }
}

// The caller holds the RM node lock and has drained all importer mappings.
unsafe fn drop_pins_locked(pins: &[MemoryPin], placement: Option<Placement>) {
    drop(placement);
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    for pin in pins {
        // SAFETY: the export transfers each pin once, under the RM node lock.
        unsafe { crate::rmapi_node::uvm_unpin_video(pin) };
    }
    #[cfg(any(not(nv_rs_unified), nv_rs_edu_guest))]
    unsafe {
        let state = nv_rs_rmapi_state;
        if !state.is_null() {
            for pin in pins {
                nv_rs_rmapi_dmabuf_unpin(state, pin);
            }
        }
    }
}

unsafe fn drop_pins(pins: Table<MemoryPin>, placement: Option<Placement>) {
    if pins.is_empty() && placement.is_none() {
        return;
    }
    #[cfg(nv_rs_unified)]
    crate::rmapi_ioctl_native::rmapi_globals::with_node_lock(|| unsafe {
        drop_pins_locked(pins.as_slice(), placement);
    });
    #[cfg(not(nv_rs_unified))]
    unsafe {
        nv_rs_rmapi_node_lock();
        drop_pins_locked(pins.as_slice(), placement);
        nv_rs_rmapi_node_unlock();
    }
}

unsafe extern "C" fn unpin_work(_: *mut b::work_struct) {
    loop {
        let entry = {
            let mut registry = REGISTRY.lock();
            let entry = registry.deferred;
            if entry.is_null() {
                return;
            }
            registry.deferred = unsafe { (*entry).next };
            entry
        };
        let mut export = unsafe { KBox::from_raw(entry) };
        unsafe { drop_pins(core::mem::take(&mut export.pins), export.placement.take()) };
    }
}

fn address(data: *mut b::dma_buf) -> *mut Export {
    unsafe { (*data).priv_.cast() }
}

unsafe extern "C" fn release(dmabuf: *mut b::dma_buf) {
    let entry = address(dmabuf);
    let mut registry = REGISTRY.lock();
    unsafe {
        unlink(&mut registry.live, entry);
        super::released();
        if (*entry).pins.is_empty() {
            drop(registry);
            // Release in process context, outside the registry and RM locks.
            if let Some(gem) = (*entry).gem.take() {
                (gem.release)(gem.object);
            }
            drop(KBox::from_raw(entry));
        } else {
            (*entry).next = registry.deferred;
            registry.deferred = entry;
            b::queue_work_on(CPU_UNBOUND, b::system_percpu_wq, work());
        }
    }
}

unsafe fn allow_dynamic(attachment: *mut b::dma_buf_attachment) -> bool {
    #[cfg(nv_rs_unified)]
    unsafe {
        if !crate::gpu_owner_native::params::dynamic_import() { return false; }
        let Some(ops) = (*attachment).importer_ops.as_ref() else { return false };
        let Some(driver) = (*(*attachment).dev).driver.as_ref() else { return false };
        if ops.invalidate_mappings.is_none() || driver.name.is_null() { return false; }
        // These unpinned importers unmap synchronously on invalidation.
        matches!(core::ffi::CStr::from_ptr(driver.name.cast()).to_bytes(),
            b"amdgpu" | b"mlx5_core" | b"nvme")
    }
    #[cfg(not(nv_rs_unified))]
    { let _ = attachment; false }
}

#[cfg(nv_rs_unified)]
fn topology_allowed(mode: u32, check: impl FnOnce()) -> bool {
    match mode {
        1 => true,
        2 => false,
        _ => {
            check();
            true
        }
    }
}

/// # Safety
/// Both devices remain referenced throughout dma_buf_attach.
#[cfg(all(nv_rs_unified, CONFIG_PCI_P2PDMA))]
unsafe fn check_topology(gpu: *mut b::pci_dev, mut client: *mut b::device) {
    #[cfg(target_arch = "x86_64")]
    {
        let bit = b::X86_FEATURE_HYPERVISOR as usize;
        // SAFETY: Boot CPU features are initialized before module load.
        if unsafe { b::boot_cpu_data.__bindgen_anon_3.x86_capability[bit / 32] } & (1 << (bit % 32)) != 0 {
            return;
        }
    }
    // The distance list is incomplete. Warn without changing admission.
    // SAFETY: The importer is pinned and the client array has one entry.
    unsafe {
        if (*client).bus == &raw const b::pci_bus_type
            && b::pci_p2pdma_distance_many(gpu, &mut client, 1, false) < 0
            && b::__printk_ratelimit(c"nv_rs_dmabuf_topology".as_ptr().cast()) != 0
        {
            b::_dev_warn(&raw mut (*gpu).dev,
                c"dma-buf: PCIe peer DMA path to %s is unverified and transfers may fail (NVreg_GrdmaPciTopoCheckOverride=1 silences this)\n".as_ptr().cast(),
                (*client).kobj.name);
        }
    }
}

unsafe extern "C" fn attach(
    dmabuf: *mut b::dma_buf,
    attachment: *mut b::dma_buf_attachment,
) -> i32 {
    if attachment.is_null() || unsafe { (*attachment).dev.is_null() } {
        return EINVAL;
    }
    if !unsafe { (*attachment).peer2peer && (b::dma_buf_attach_revocable(attachment) || allow_dynamic(attachment)) } {
        return EOPNOTSUPP;
    }
    #[cfg(nv_rs_unified)]
    if !topology_allowed(crate::gpu_owner_native::params::p2p_topology(), || {
        #[cfg(CONFIG_PCI_P2PDMA)]
        // SAFETY: The attachment retains its device and the export owns
        // the GPU reference independently of BAR1 revocation.
        unsafe { check_topology((*address(dmabuf)).device, (*attachment).dev) };
    }) {
        return EOPNOTSUPP;
    }
    let _registry = REGISTRY.lock();
    if unsafe { (*address(dmabuf)).unavailable(false) } {
        ENODEV
    } else {
        0
    }
}

unsafe extern "C" fn pin(attachment: *mut b::dma_buf_attachment) -> i32 {
    if unsafe { b::dma_buf_attach_revocable(attachment) } { 0 } else { EOPNOTSUPP }
}
unsafe extern "C" fn unpin(_: *mut b::dma_buf_attachment) {}

fn segments(extents: &[Extent]) -> impl Iterator<Item = Extent> + '_ {
    let mut index = 0;
    let mut run = Extent {
        physical: 0,
        size: 0,
    };
    core::iter::from_fn(move || {
        if run.size == 0 {
            run = *extents.get(index)?;
            index = index.wrapping_add(1);
            while let Some(next) = extents.get(index) {
                if run.physical.wrapping_add(run.size) != next.physical {
                    break;
                }
                run.size = run.size.wrapping_add(next.size);
                index = index.wrapping_add(1);
            }
        }
        let segment = Extent {
            physical: run.physical,
            size: run.size.min(SEGMENT_LIMIT),
        };
        run.physical = run.physical.wrapping_add(segment.size);
        run.size = run.size.wrapping_sub(segment.size);
        Some(segment)
    })
}

unsafe fn unmap_entries(
    device: *mut b::device,
    table: *mut b::sg_table,
    count: u32,
    direction: b::dma_data_direction,
) {
    unsafe {
        let mut sg = (*table).sgl;
        for _ in 0..count {
            b::dma_unmap_resource(
                device,
                (*sg).dma_address,
                (*sg).dma_length as usize,
                direction,
                DMA_ATTR as _,
            );
            sg = b::sg_next(sg);
        }
    }
}

/// The caller holds a dma-buf reference. For deferred exports acquire RM
/// before the registry, rechecking revocation inside the operation.
unsafe fn with_mapping<T>(raw: *mut Export, f: impl FnOnce(&mut Export) -> T) -> T {
    let _registry = REGISTRY.lock();
    #[cfg(nv_rs_unified)]
    if unsafe { (*raw).deferred } {
        drop(_registry);
        return crate::rmapi_ioctl_native::rmapi_globals::with_node_lock(|| {
            let _registry = REGISTRY.lock();
            let entry = unsafe { &mut *raw };
            let result = f(entry);
            entry.release_idle();
            result
        });
    }
    f(unsafe { &mut *raw })
}

unsafe extern "C" fn map(
    attachment: *mut b::dma_buf_attachment,
    direction: b::dma_data_direction,
) -> *mut b::sg_table {
    unsafe {
        with_mapping(address((*attachment).dmabuf), |entry| map_locked(entry, attachment, direction))
    }
}

unsafe fn map_locked(
    entry: &mut Export,
    attachment: *mut b::dma_buf_attachment,
    direction: b::dma_data_direction,
) -> *mut b::sg_table {
    if entry.unavailable(false)
        || (entry.gem.is_none() && !unsafe { b::pci_device_is_present(entry.device) })
    {
        return err_ptr(ENODEV);
    }
    if !entry.complete() {
        return err_ptr(EINVAL);
    }
    let Some(maps) = entry.maps.checked_add(1) else {
        return err_ptr(EINVAL);
    };
    if let Err(error) = entry.ensure_placed() {
        return err_ptr(error);
    }
    let Some(total) = segments(entry.mapped_extents()).try_fold(0u32, |n, _| n.checked_add(1))
    else {
        return err_ptr(EINVAL);
    };
    if total == 0 {
        return err_ptr(EINVAL);
    }
    let Ok(mut table) = KBox::new(b::sg_table::default(), GFP_KERNEL) else {
        return err_ptr(ENOMEM);
    };
    let rc = unsafe { b::sg_alloc_table(&raw mut *table, total, b::GFP_KERNEL) };
    if rc != 0 {
        return err_ptr(rc);
    }
    let device = unsafe { (*attachment).dev };
    let mut sg = table.sgl;
    let mut mapped = 0u32;
    for segment in segments(entry.mapped_extents()) {
        let dma = unsafe {
            b::dma_map_resource(
                device,
                segment.physical,
                segment.size as usize,
                direction,
                DMA_ATTR as _,
            )
        };
        if dma == u64::MAX {
            unsafe {
                unmap_entries(device, &raw mut *table, mapped, direction);
                b::sg_free_table(&raw mut *table);
            }
            return err_ptr(EIO);
        }
        unsafe {
            (*sg).dma_address = dma;
            (*sg).dma_length = segment.size as u32;
            sg = b::sg_next(sg);
        }
        mapped = mapped.wrapping_add(1);
    }
    table.nents = mapped;
    entry.maps = maps;
    entry.peer_mapped = true;
    KBox::into_raw(table)
}

unsafe extern "C" fn unmap(
    attachment: *mut b::dma_buf_attachment,
    table: *mut b::sg_table,
    direction: b::dma_data_direction,
) {
    unsafe {
        unmap_entries((*attachment).dev, table, (*table).nents, direction);
        b::sg_free_table(table);
        drop(KBox::from_raw(table));
        with_mapping(address((*attachment).dmabuf), |entry| {
            entry.maps = entry.maps.saturating_sub(1);
        });
    }
}

unsafe extern "C" fn fault(vmf: *mut b::vm_fault) -> b::vm_fault_t {
    let fault = unsafe { &(*vmf).__bindgen_anon_1 };
    let vma = fault.vma;
    let _registry = REGISTRY.lock();
    let entry = unsafe { &*(*vma).vm_private_data.cast::<Export>() };
    if !entry.unavailable(true) {
        let mut offset = (fault.pgoff as u64).wrapping_shl(b::PAGE_SHIFT);
        for piece in entry.mapped_extents() {
            if offset < piece.size {
                return unsafe {
                    b::vmf_insert_pfn(
                        vma,
                        fault.address,
                        (piece.physical.wrapping_add(offset) >> b::PAGE_SHIFT) as usize,
                    )
                };
            }
            offset = offset.wrapping_sub(piece.size);
        }
    }
    b::vm_fault_reason_VM_FAULT_SIGBUS
}

// Linux calls open for clones and splits. The initial VMA is counted in mmap.
unsafe extern "C" fn vma_open(vma: *mut b::vm_area_struct) {
    let _registry = REGISTRY.lock();
    let entry = unsafe { &mut *(*vma).vm_private_data.cast::<Export>() };
    if entry.deferred {
        entry.vmas = entry.vmas.saturating_add(1);
    }
}

unsafe extern "C" fn vma_close(vma: *mut b::vm_area_struct) {
    unsafe {
        with_mapping((*vma).vm_private_data.cast(), |entry| {
            entry.vmas = entry.vmas.saturating_sub(1);
        });
    }
}

struct VmaOps(b::vm_operations_struct);
// The callback table is immutable.
unsafe impl Sync for VmaOps {}
static VMA_OPS: VmaOps = VmaOps(b::vm_operations_struct {
    fault: Some(fault),
    open: Some(vma_open),
    close: Some(vma_close),
    ..unsafe { core::mem::MaybeUninit::zeroed().assume_init() }
});

#[cfg(target_arch = "aarch64")]
fn writecombine(protection: b::pgprot_t) -> b::pgprot_t {
    // Match arm64 pgprot_writecombine: replace AttrIndx and disallow execution.
    const ATTR_INDEX_MASK: u64 = 7 << 2;
    const PXN: u64 = 1 << 53;
    const UXN: u64 = 1 << 54;
    b::pgprot_t {
        pgprot: (protection.pgprot & !ATTR_INDEX_MASK)
            | (u64::from(b::MT_NORMAL_NC) << 2)
            | PXN
            | UXN,
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn writecombine(protection: b::pgprot_t) -> b::pgprot_t {
    unsafe { b::pgprot_writecombine(protection) }
}

unsafe extern "C" fn mmap(dmabuf: *mut b::dma_buf, vma: *mut b::vm_area_struct) -> i32 {
    unsafe { with_mapping(address(dmabuf), |entry| mmap_locked(entry, vma)) }
}

unsafe fn mmap_locked(entry: &mut Export, vma: *mut b::vm_area_struct) -> i32 {
    if !entry.allow_mmap {
        return EPERM;
    }
    if entry.unavailable(true) {
        return ENODEV;
    }
    unsafe {
        let range = &(*vma).__bindgen_anon_1.__bindgen_anon_1;
        let length = range.vm_end.wrapping_sub(range.vm_start);
        let offset = ((*vma).vm_pgoff as u64).wrapping_shl(b::PAGE_SHIFT);
        let flags = &raw mut (*vma).__bindgen_anon_2.flags.__vma_flags[0];
        let current = flags.read();
        if !entry.complete()
            || current & b::VM_SHARED == 0
            || length == 0
            || entry
                .total_size
                .checked_sub(offset)
                .is_none_or(|left| (length as u64) > left)
        {
            return EINVAL;
        }
        if entry.deferred {
            if let Err(error) = entry.ensure_placed() {
                return error;
            }
            entry.vmas = entry.vmas.saturating_add(1);
        }
        (*vma).vm_page_prot = writecombine((*vma).vm_page_prot);
        flags.write(current | b::VM_IO | b::VM_PFNMAP | b::VM_DONTEXPAND | b::VM_DONTDUMP);
        (*vma).vm_ops = &raw const VMA_OPS.0;
        (*vma).vm_private_data = (entry as *mut Export).cast();
    }
    0
}

static OPS: SharedOps = SharedOps(b::dma_buf_ops {
    attach: Some(attach),
    detach: None,
    pin: Some(pin),
    unpin: Some(unpin),
    map_dma_buf: Some(map),
    unmap_dma_buf: Some(unmap),
    release: Some(release),
    begin_cpu_access: None,
    end_cpu_access: None,
    mmap: Some(mmap),
    vmap: None,
    vunmap: None,
});

fn remove_in_progress(registry: &Registry, device: *mut b::pci_dev) -> bool {
    let mut cursor = registry.removing;
    unsafe {
        while let Some(entry) = cursor.as_ref() {
            if entry.device == device {
                return true;
            }
            cursor = entry.next;
        }
    }
    false
}

fn batch_size(extents: &[Extent], available: u64) -> Option<u64> {
    let mut size = 0u64;
    for extent in extents {
        if extent.size == 0
            || (extent.size | extent.physical) & PAGE_MASK != 0
            || extent.physical.checked_add(extent.size).is_none()
        {
            return None;
        }
        size = size.checked_add(extent.size)?;
    }
    (size != 0 && size <= available).then_some(size)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_vram_export_create(batch: *const Batch) -> *mut b::dma_buf {
    unsafe { create(&*batch, false, None) }
}

#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
pub(super) unsafe fn export_raw(device: *mut b::pci_dev, base: u64, offset: u64, size: u64) -> *mut b::dma_buf {
    let extent = Extent { physical: base + offset, size };
    let batch = Batch {
        device, owner: 0, client: 0, gpu: u32::MAX, total_objects: 0, total_size: size,
        allow_mmap: false, extents: &extent, extent_count: 1,
        pins: ptr::NonNull::<MemoryPin>::dangling().as_ptr(), pin_count: 0,
    };
    unsafe { create(&batch, true, None) }
}

/// Export a static BAR1 GEM allocation. dma_buf_export takes the module pin
/// before publishing the buffer. The caller transfers a GEM ref on success
/// and keeps it on failure. The GEM owns the reservation object.
///
/// # Safety
/// The allocation must cover [physical, physical + size). Device, owner, GEM
/// and reservation must stay valid through release, including DRM unplug.
#[no_mangle]
pub unsafe fn nv_rs_dmabuf_export_gem(
    device: *mut b::pci_dev,
    physical: u64,
    size: u64,
    flags: i32,
    object: *mut core::ffi::c_void,
    owner: *mut b::module,
    reservation: *mut b::dma_resv,
    release: unsafe fn(*mut core::ffi::c_void),
) -> *mut b::dma_buf {
    if owner.is_null() || object.is_null() || reservation.is_null() {
        return err_ptr(EINVAL);
    }
    let extent = Extent { physical, size };
    let batch = Batch {
        device, owner: 0, client: 0, gpu: u32::MAX, total_objects: 0, total_size: size,
        allow_mmap: true, extents: &extent, extent_count: 1,
        pins: ptr::NonNull::<MemoryPin>::dangling().as_ptr(), pin_count: 0,
    };
    let gem = Gem { owner, object, reservation, release, flags };
    unsafe { create(&batch, true, Some(gem)) }
}

/// # Safety
/// Caller holds a dma-buf reference covering the borrowed object and must
/// additionally check that the returned GEM belongs to its own drm_device.
#[no_mangle]
pub unsafe fn nv_rs_dmabuf_import_gem(
    buf: *mut b::dma_buf,
    owner: *mut b::module,
) -> *mut core::ffi::c_void {
    if buf.is_null() || unsafe { (*buf).ops } != &raw const OPS.0 {
        return ptr::null_mut();
    }
    let _registry = REGISTRY.lock();
    let entry = unsafe { &*address(buf) };
    entry.gem.filter(|gem| gem.owner == owner && !entry.unavailable(false))
        .map_or(ptr::null_mut(), |gem| gem.object)
}

/// # Safety
/// Called after DRM unplug closes admission, before detaching GEM memory.
#[no_mangle]
pub unsafe fn nv_rs_dmabuf_revoke_gem(device: *mut b::pci_dev) {
    unsafe { revoke(device, Scope::Gem) };
}

unsafe fn create(batch: &Batch, raw_export: bool, gem: Option<Gem>) -> *mut b::dma_buf {
    let total_objects = batch.total_objects as usize;
    if batch.device.is_null()
        || (total_objects == 0 && !raw_export)
        || total_objects > MAX_OBJECTS
        || (batch.pin_count == 0 && !raw_export)
        || batch.pin_count > total_objects
        || batch.extent_count == 0
        || batch.extent_count > MAX_EXTENTS
        || batch.total_size & PAGE_MASK != 0
    {
        return err_ptr(EINVAL);
    }
    let extents = unsafe { slice::from_raw_parts(batch.extents, batch.extent_count) };
    let pins = unsafe { slice::from_raw_parts(batch.pins, batch.pin_count) };
    let Some(size) = batch_size(extents, batch.total_size) else {
        return err_ptr(EINVAL);
    };
    if batch.pin_count == total_objects && size != batch.total_size {
        return err_ptr(EINVAL);
    }

    let deferred = pins.first().is_some_and(abi::deferred);
    if pins.iter().any(|p| abi::deferred(p) != deferred) {
        return err_ptr(EINVAL);
    }
    let mut entry = Export {
        sequence: 0,
        gem,
        next: ptr::null_mut(),
        dmabuf: ptr::null_mut(),
        device: unsafe { b::pci_dev_get(batch.device) },
        owner: batch.owner,
        client: batch.client,
        gpu: batch.gpu,
        total_objects,
        total_size: batch.total_size,
        filled_size: size,
        allow_mmap: batch.allow_mmap,
        #[cfg(nv_rs_unified)]
        power: match crate::pci_adapter_native::rtd3::active(batch.device) {
            Ok(hold) => hold,
            Err(error) => {
                unsafe { b::pci_dev_put(batch.device) };
                return err_ptr(error);
            }
        },
        revoked: false,
        peer_mapped: false,
        maps: 0,
        vmas: 0,
        deferred,
        placement: None,
        extents: Table::new(),
        pins: Table::new(),
    };
    if entry.extents.extend_from_slice(extents).is_err()
        || entry.pins.extend_from_slice(pins).is_err()
    {
        return err_ptr(ENOMEM);
    }
    let Ok(mut private) = KBox::new(entry, GFP_KERNEL) else {
        return err_ptr(ENOMEM);
    };
    let mut registry = REGISTRY.lock();
    if remove_in_progress(&registry, batch.device) {
        return err_ptr(ENODEV);
    }
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    {
        use crate::rmapi_ioctl_native::rmapi_bar1_dynamic as bar1;
        if pins.iter().any(abi::needs_dynamic) && !bar1::live(batch.gpu) {
            return err_ptr(ENODEV);
        }
        if raw_export && bar1::static_limit(batch.device)
            .is_some_and(|limit| Scope::above(batch.device, limit).matches(&private))
        {
            return err_ptr(-(b::ERANGE as i32));
        }
    }
    #[cfg(nv_rs_unified)]
    {
        let Some(sequence) = suspend::admit(batch.device) else { return err_ptr(ENODEV) };
        private.sequence = sequence;
    }
    let raw = KBox::into_raw(private);
    let info = b::dma_buf_export_info {
        exp_name: c"nvidia_rs".as_ptr().cast(),
        owner: gem.map_or(&raw mut b::__this_module, |g| g.owner),
        ops: &raw const OPS.0,
        size: batch.total_size as usize,
        flags: gem.map_or((b::O_RDWR | b::O_CLOEXEC) as i32, |g| g.flags),
        resv: gem.map_or(ptr::null_mut(), |g| g.reservation),
        priv_: raw.cast(),
    };
    let dmabuf = unsafe { b::dma_buf_export(&info) };
    if is_err(dmabuf) {
        unsafe { drop(KBox::from_raw(raw)) };
    } else {
        unsafe {
            (*raw).dmabuf = dmabuf;
            (*raw).next = registry.live;
        }
        super::exported();
        registry.live = raw;
    }
    dmabuf
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_vram_export_append(fd: i32, index: u32, batch: *const Batch) -> i32 {
    let batch = unsafe { &*batch };
    let dmabuf = unsafe { b::dma_buf_get(fd) };
    if is_err(dmabuf) {
        return dmabuf as isize as i32;
    }
    let result = (|| {
        if unsafe { (*dmabuf).ops } != &raw const OPS.0 {
            return Err(EINVAL);
        }
        let _registry = REGISTRY.lock();
        let entry = unsafe { &mut *address(dmabuf) };
        if entry.unavailable(false) {
            return Err(ENODEV);
        }
        if entry.device != batch.device
            || entry.owner != batch.owner
            || entry.client != batch.client
            || entry.gpu != batch.gpu
            || entry.pins.len() != index as usize
            || entry.total_objects != batch.total_objects as usize
            || batch.pin_count == 0
            || batch.pin_count > entry.total_objects.saturating_sub(entry.pins.len())
            || batch.extent_count > MAX_EXTENTS.saturating_sub(entry.extents.len())
        {
            return Err(EINVAL);
        }
        let extents = unsafe { slice::from_raw_parts(batch.extents, batch.extent_count) };
        let pins = unsafe { slice::from_raw_parts(batch.pins, batch.pin_count) };
        if pins.iter().any(|p| abi::deferred(p) != entry.deferred) {
            return Err(EINVAL);
        }
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        if pins.iter().any(abi::needs_dynamic)
            && !crate::rmapi_ioctl_native::rmapi_bar1_dynamic::live(batch.gpu)
        {
            return Err(ENODEV);
        }
        let size =
            batch_size(extents, entry.total_size.wrapping_sub(entry.filled_size)).ok_or(EINVAL)?;
        let filled = entry.filled_size.wrapping_add(size);
        if entry.pins.len().wrapping_add(pins.len()) == entry.total_objects
            && filled != entry.total_size
        {
            return Err(EINVAL);
        }
        entry.extents.reserve(extents.len()).map_err(|_| ENOMEM)?;
        entry.pins.reserve(pins.len()).map_err(|_| ENOMEM)?;
        entry
            .extents
            .extend_from_slice(extents)
            .map_err(|_| ENOMEM)?;
        entry.pins.extend_from_slice(pins).map_err(|_| ENOMEM)?;
        entry.filled_size = filled;
        Ok(())
    })();
    unsafe { b::dma_buf_put(dmabuf) };
    result.err().unwrap_or(0)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_vram_export_remove(device: *mut b::pci_dev, removal: *mut Removal) {
    unsafe { revoke(device, Scope::Removal(removal)) };
}

enum Scope {
    Gem,
    All,
    Removal(*mut Removal),
    Dynamic,
    Above { base: u64, limit: u64 },
}

impl Scope {
    fn above(device: *mut b::pci_dev, limit: u64) -> Self {
        // SAFETY: the caller holds a PCI reference through publication or revocation.
        let base = unsafe {
            let index = crate::pci_adapter_native::GpuBar::Video.resource_index(device);
            (*device).resource[index].start as u64
        };
        Self::Above { base, limit }
    }

    // REGISTRY serializes map, unmap, VMA close and placement inspection. An
    // idle deferred export has no bus addresses. A new placement may acquire
    // a dynamic cookie even if all pins were static at export time.
    fn matches(&self, entry: &Export) -> bool {
        let dynamic = || {
            entry.placement.as_ref().is_some_and(|p| p.cookie != 0)
                || entry.pins.iter().any(abi::needs_dynamic)
        };
        match *self {
            Self::Gem => entry.gem.is_some(),
            Self::All | Self::Removal(_) => true,
            Self::Dynamic => dynamic(),
            Self::Above { base, limit } => {
                !dynamic() && entry.mapped_extents().iter().any(|extent| {
                    base == 0 || extent.physical.checked_sub(base).is_none_or(|offset| {
                        offset >= limit || extent.size > limit - offset
                    })
                })
            }
        }
    }
}

pub(crate) fn revoke_above(device: *mut b::pci_dev, limit: u64) {
    unsafe { revoke(device, Scope::above(device, limit)) };
}

pub(crate) fn revoke_all_pdev(device: *mut b::pci_dev) {
    unsafe { revoke(device, Scope::All) };
}

pub(crate) fn revoke_dynamic(device: *mut b::pci_dev) {
    unsafe { revoke(device, Scope::Dynamic) };
}

// Called after PM-loss quarantine and before tearing down BAR1, under RMAPI.
// Each entry holds a dma-buf reference until its dynamic translations are gone.
pub(crate) unsafe fn drop_revoked_pins(gpu: u32) {
    loop {
        let entry = {
            let mut registry = REGISTRY.lock();
            let mut cursor = registry.revoked;
            unsafe {
                while !cursor.is_null() && (*cursor).gpu != gpu { cursor = (*cursor).next; }
                if cursor.is_null() { return; }
                unlink(&mut registry.revoked, cursor);
            }
            cursor
        };
        unsafe {
            let (pins, placement) = {
                let _registry = REGISTRY.lock();
                (core::mem::take(&mut (*entry).pins), (*entry).placement.take())
            };
            drop_pins_locked(pins.as_slice(), placement);
            b::dma_buf_put((*entry).dmabuf);
        }
    }
}

unsafe fn revoke(device: *mut b::pci_dev, scope: Scope) {
    let _serialize = REVOKING.lock();
    let mut revoking = ptr::null_mut();
    {
        let mut registry = REGISTRY.lock();
        if let Scope::Removal(removal) = scope {
            unsafe { removal.write(Removal { device, next: registry.removing }) };
            registry.removing = removal;
            // Removal also owns any runtime revocation still awaiting teardown.
            let mut link = &raw mut registry.revoked;
            unsafe {
                while !(*link).is_null() {
                    let e = *link;
                    if (*e).device == device {
                        *link = (*e).next;
                        (*e).next = revoking;
                        revoking = e;
                    } else { link = &raw mut (*e).next; }
                }
            }
        }
        let mut cursor = registry.live;
        while !cursor.is_null() {
            unsafe {
                let next = (*cursor).next;
                if (*cursor).device == device && scope.matches(&*cursor) {
                    (*cursor).revoked = true;
                    #[cfg(nv_rs_unified)]
                    drop((*cursor).power.take());
                    let dmabuf = (*cursor).dmabuf;
                    if !b::get_file_active(&raw mut (*dmabuf).file).is_null() {
                        unlink(&mut registry.live, cursor);
                        (*cursor).next = revoking;
                        revoking = cursor;
                    }
                }
                cursor = next;
            }
        }
    }

    // Faults refuse revoked exports. Invalidate every CPU VMA before waiting for importers.
    let mut cursor = revoking;
    while !cursor.is_null() {
        unsafe {
            let file = (*(*cursor).dmabuf).file;
            b::unmap_mapping_range((*file).f_mapping, 0, 0, 1);
            cursor = (*cursor).next;
        }
    }

    cursor = revoking;
    while !cursor.is_null() {
        unsafe {
            let dmabuf = (*cursor).dmabuf;
            let resv = (*dmabuf).resv;
            b::ww_mutex_lock(&raw mut (*resv).lock, ptr::null_mut());
            b::dma_buf_invalidate_mappings(dmabuf);
            b::ww_mutex_unlock(&raw mut (*resv).lock);
            cursor = (*cursor).next;
        }
    }

    while !revoking.is_null() {
        unsafe {
            let dmabuf = (*revoking).dmabuf;
            let next = (*revoking).next;
            b::dma_resv_wait_timeout(
                (*dmabuf).resv,
                b::dma_resv_usage_DMA_RESV_USAGE_BOOKKEEP,
                false,
                isize::MAX as usize,
            );
            loop {
                let registry = REGISTRY.lock();
                let idle = (*revoking).maps == 0;
                drop(registry);
                if idle {
                    break;
                }
                b::msleep(1);
            }
            if matches!(scope, Scope::Dynamic | Scope::All) && (*revoking).gem.is_none() && !(*revoking).pins.is_empty() {
                let mut registry = REGISTRY.lock();
                (*revoking).next = registry.revoked;
                registry.revoked = revoking;
                revoking = next;
                continue;
            }
            let (pins, placement) = {
                let _registry = REGISTRY.lock();
                (core::mem::take(&mut (*revoking).pins), (*revoking).placement.take())
            };
            drop_pins(pins, placement);
            b::dma_buf_put(dmabuf);
            revoking = next;
        }
    }

    // For files whose last reference was already dropping, wait for release to queue their pins.
    loop {
        let registry = REGISTRY.lock();
        let mut cursor = registry.live;
        unsafe {
            while !cursor.is_null() && ((*cursor).device != device || !scope.matches(&*cursor)) {
                cursor = (*cursor).next;
            }
        }
        drop(registry);
        if cursor.is_null() {
            break;
        }
        unsafe { b::msleep(1) };
    }
    flush_unpins();
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_vram_export_remove_done(removal: *mut Removal) {
    let mut registry = REGISTRY.lock();
    let mut link = &raw mut registry.removing;
    unsafe {
        while !link.read().is_null() {
            let entry = link.read();
            if entry == removal {
                link.write((*entry).next);
                break;
            }
            link = &raw mut (*entry).next;
        }
    }
}
