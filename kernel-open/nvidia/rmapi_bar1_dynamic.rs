// SPDX-License-Identifier: MIT

//! Revocable userspace mappings of the dynamic BAR1 aperture.

use core::{mem::MaybeUninit, pin::Pin, ptr};
use kernel::{alloc::{flags::GFP_KERNEL, KBox}, bindings as b, sync::Mutex};

use super::{
    gpu_node,
    rmapi_device_state::DeviceLock,
    rmapi_mmio::Scatter,
    FileContext, MAX_GPUS,
};

pub(crate) use super::rmapi_bar1_lifecycle::*;

const PAGE_SHIFT: u32 = b::PAGE_SHIFT;
const PAGE_SIZE: u64 = 1 << PAGE_SHIFT;
const SIGBUS: b::vm_fault_t = b::vm_fault_reason_VM_FAULT_SIGBUS;
const NOT_SUPPORTED: u32 = 0x56;
const IN_USE: u32 = 0x63;
const NO_MEMORY: u32 = 0x51;

struct Mapping {
    next: *mut Mapping,
    file: *mut b::file,
    minor: u32,
    generation: u32,
    gpu: u32,
    cookie: u64,
    pgoff: u64,
    bytes: u64,
    read_only: bool,
    revoked: bool,
    vmas: usize,
    scatter: Scatter,
    wc_registered: bool,
}

impl Mapping {
    // Fault-inserted PFNs inherit the registered memory type on x86.
    // A refusal leaves the entire mapping usable with the default type.
    #[cfg(target_arch = "x86_64")]
    fn register_wc(&mut self) {
        let segments = self.scatter.segments();
        for (index, segment) in segments.iter().enumerate() {
            if unsafe { b::arch_io_reserve_memtype_wc(segment.io_phys, segment.io_bytes) } != 0 {
                for prior in segments[..index].iter().rev() {
                    unsafe { b::arch_io_free_memtype_wc(prior.io_phys, prior.io_bytes) };
                }
                return;
            }
        }
        self.wc_registered = true;
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        if self.wc_registered {
            for segment in self.scatter.segments() {
                unsafe { b::arch_io_free_memtype_wc(segment.io_phys, segment.io_bytes) };
            }
        }
    }
}

struct Registry {
    head: *mut Mapping,
    next_pgoff: u64,
}

// The registry lock serializes access. The file owns the record until revocation
// and the last VMA close, or through file release if it was never mapped.
unsafe impl Send for Registry {}

kernel::sync::global_lock! {
    unsafe(uninit) static MAPPINGS: Mutex<Registry> = Registry {
        head: ptr::null_mut(), next_pgoff: 1 << 24,
    };
}

// Serialize the mark-and-zap operation until all CPU PTEs have been removed.
kernel::sync::global_lock! {
    unsafe(uninit) static REVOKE: Mutex<()> = ();
}

pub(super) fn init() {
    unsafe {
        super::rmapi_bar1_lifecycle::init_workers();
        MAPPINGS.init();
        REVOKE.init();
    }
}

pub(crate) fn ready(gpu: u32, dynamic: bool, static_end: u64) {
    let dev = {
        let _revoke = REVOKE.lock();
        let _maps = MAPPINGS.lock();
        let lock = DeviceLock::lock();
        let Some(node) = lock.node(gpu) else { return };
        unsafe {
            if (*node).dyn_bar1_lost || (*node).bar1.pm_blocked { return; }
            (*node).dyn_bar1_live = dynamic;
            (*node).static_bar1_end = Some(static_end);
            b::pci_dev_get((*node).pdev)
        }
    };
    if !dev.is_null() {
        // An export may have been admitted before verification. Never wait for
        // an importer with the device spinlock or mapping locks held.
        crate::dmabuf_native::vram::revoke_above(dev, static_end);
        unsafe { b::pci_dev_put(dev) };
    }
}

/// A successful root rollback withdraws the verified ceiling. A lost
/// device must keep its fail-closed limit until it is probed again.
pub(crate) fn clear_static(gpu: u32) {
    let _revoke = REVOKE.lock();
    let _maps = MAPPINGS.lock();
    let lock = DeviceLock::lock();
    let Some(node) = lock.node(gpu) else { return };
    // SAFETY: the device lock stabilizes the live node and both fields.
    unsafe {
        if !(*node).dyn_bar1_lost {
            (*node).dyn_bar1_live = false;
            (*node).static_bar1_end = None;
        }
    }
}

pub(crate) fn static_limit(dev: *mut b::pci_dev) -> Option<u64> {
    let _lock = DeviceLock::lock();
    (0..MAX_GPUS).find_map(|i| unsafe {
        let node = gpu_node(i);
        if !(*node).live || (*node).pdev != dev { return None; }
        if (*node).bar1.pm_blocked || (*node).dyn_bar1_lost { Some(0) } else { (*node).static_bar1_end }
    })
}

pub(crate) fn live(gpu: u32) -> bool {
    let device = DeviceLock::lock();
    device.node(gpu).is_some_and(|node| unsafe {
        (*node).dyn_bar1_live && !(*node).dyn_bar1_lost
    })
}

fn admitted(minor: u32, generation: u32) -> bool {
    if minor as usize >= MAX_GPUS {
        return false;
    }
    let _device = DeviceLock::lock();
    unsafe {
        let node = gpu_node(minor as usize);
        (*node).live && (*node).generation == generation && (*node).dyn_bar1_live
            && !(*node).dyn_bar1_lost && !(*node).pdev.is_null()
    }
}

fn find(registry: &Registry, file: *mut b::file) -> *mut Mapping {
    let mut current = registry.head;
    while !current.is_null() {
        unsafe {
            if (*current).file == file && !(*current).revoked {
                return current;
            }
            current = (*current).next;
        }
    }
    ptr::null_mut()
}

pub(super) fn occupied(file: *mut b::file) -> bool {
    !find(&MAPPINGS.lock(), file).is_null()
}

/// Caller holds the RMAPI lock and a file reference.
pub(super) unsafe fn register(
    context: *mut FileContext,
    gpu: u32,
    cookie: u64,
    bytes: u64,
    read_only: bool,
    scatter: Scatter,
) -> Result<(), u32> {
    let (file, minor, generation) = unsafe { ((*context).file, (*context).gpu as u32, (*context).generation) };
    let mut entry = KBox::new(Mapping {
        next: ptr::null_mut(), file, minor, generation, gpu, cookie,
        pgoff: 0, bytes, read_only, revoked: false, vmas: 0, scatter, wc_registered: false,
    }, GFP_KERNEL).map_err(|_| NO_MEMORY)?;
    let mut registry = MAPPINGS.lock();
    if !admitted(minor, generation) {
        return Err(NOT_SUPPORTED);
    }
    if !find(&registry, file).is_null() {
        return Err(IN_USE);
    }
    let next = registry.next_pgoff.checked_add(bytes / PAGE_SIZE)
        .filter(|pgoff| *pgoff <= super::rmapi_sleep_io::FIRST_PAGE)
        .ok_or(NO_MEMORY)?;
    #[cfg(target_arch = "x86_64")]
    entry.register_wc();
    entry.pgoff = registry.next_pgoff;
    entry.next = registry.head;
    registry.head = KBox::into_raw(entry);
    registry.next_pgoff = next;
    Ok(())
}

unsafe fn unlink(registry: &mut Registry, entry: *mut Mapping) {
    let mut link = &raw mut registry.head;
    unsafe {
        while !(*link).is_null() {
            if *link == entry {
                *link = (*entry).next;
                drop(KBox::from_raw(entry));
                return;
            }
            link = &raw mut (**link).next;
        }
    }
}

pub(super) fn release(file: *mut b::file) {
    let _revoke = REVOKE.lock();
    let mut registry = MAPPINGS.lock();
    let mut current = registry.head;
    unsafe {
        while !current.is_null() {
            let next = (*current).next;
            if (*current).file == file {
                unlink(&mut registry, current);
            }
            current = next;
        }
    }
}

fn revoke_locked(mut matches: impl FnMut(&Mapping) -> bool) {
    loop {
        let range = {
            let mut registry = MAPPINGS.lock();
            let mut entry = registry.head;
            let mut range = None;
            unsafe {
                while !entry.is_null() {
                    if !(*entry).revoked && matches(&*entry) {
                        (*entry).revoked = true;
                        let file = b::get_file_active(&raw mut (*entry).file);
                        if !file.is_null() {
                            range = Some((file, ((*entry).pgoff << PAGE_SHIFT) as i64, (*entry).bytes as i64));
                        }
                        if (*entry).vmas == 0 {
                            unlink(&mut registry, entry);
                        }
                        break;
                    }
                    entry = (*entry).next;
                }
            }
            (range, !entry.is_null())
        };
        if let (Some((file, offset, bytes)), _) = range {
            unsafe {
                b::unmap_mapping_range((*file).f_mapping, offset, bytes, 1);
                b::fput(file);
            }
        } else if !range.1 {
            break;
        }
    }
}

/// Zap CPU PTEs without revoking the mapping. A resumed VMA retains the
/// same cookie. REVOKE protects non-revoked entries across the unlocked zap.
pub(super) fn pause(minor: u32, generation: u32) {
    let _revoke = REVOKE.lock();
    let mut registry = MAPPINGS.lock();
    let mut entry = registry.head;
    // SAFETY: release and revocation need REVOKE. close can unlink only a
    // revoked entry, so read the next link only after taking MAPPINGS again.
    unsafe {
        while !entry.is_null() {
            if !(*entry).revoked && (*entry).minor == minor && (*entry).generation == generation {
                let file = b::get_file_active(&raw mut (*entry).file);
                if !file.is_null() {
                    let offset = ((*entry).pgoff << PAGE_SHIFT) as i64;
                    let bytes = (*entry).bytes as i64;
                    drop(registry);
                    b::unmap_mapping_range((*file).f_mapping, offset, bytes, 1);
                    b::fput(file);
                    registry = MAPPINGS.lock();
                }
            }
            entry = (*entry).next;
        }
    }
    drop(registry);
}

pub(crate) fn revoke_cookie(gpu: u32, cookie: u64) {
    if cookie != 0 {
        let _revoke = REVOKE.lock();
        revoke_locked(|entry| entry.gpu == gpu && entry.cookie == cookie);
    }
}

pub(super) fn revoke_minor(minor: u32, generation: u32) {
    drain_worker(minor as usize);
    let _revoke = REVOKE.lock();
    revoke_locked(|entry| entry.minor == minor && entry.generation == generation);
}

pub(crate) fn revoke_runtime(gpu: u32, lost: bool, revoke_exports: bool) {
    let mut dev = ptr::null_mut();
    let _revoke = REVOKE.lock();
    {
        let _maps = MAPPINGS.lock();
        let device = DeviceLock::lock();
        if let Some(node) = device.node(gpu) {
            unsafe {
                (*node).dyn_bar1_live = false;
                (*node).dyn_bar1_lost |= lost;
                if lost { (*node).static_bar1_end = Some(0); }
                if revoke_exports { dev = b::pci_dev_get((*node).pdev); }
            }
        }
    }
    revoke_locked(|entry| entry.gpu == gpu);
    drop(_revoke);
    if !dev.is_null() {
        crate::dmabuf_native::vram::revoke_dynamic(dev);
        unsafe { b::pci_dev_put(dev) };
    }
}

pub(super) unsafe fn mmap(
    file: *mut b::file, vma: *mut b::vm_area_struct, bytes: usize,
) -> Option<i32> {
    let registry = MAPPINGS.lock();
    let entry = find(&registry, file);
    if entry.is_null() {
        return None;
    }
    unsafe {
        if !admitted((*entry).minor, (*entry).generation) {
            return Some(-(b::ENODEV as i32));
        }
        if bytes == 0 || bytes as u64 > (*entry).bytes {
            return Some(-(b::ERANGE as i32));
        }
        super::rmapi_mmap::apply_protection(vma, if (*entry).read_only { 1 } else { 3 }, 2);
        super::rmapi_mmap::update_flags(vma, 0, super::rmapi_mmap::IO_FLAGS);
        (*entry).vmas += 1;
        (*vma).vm_pgoff = (*entry).pgoff as usize;
        (*vma).vm_private_data = entry.cast();
        (*vma).vm_ops = &raw const OPS;
    }
    Some(0)
}

unsafe extern "C" fn open(vma: *mut b::vm_area_struct) {
    let _registry = MAPPINGS.lock();
    unsafe { (*(*vma).vm_private_data.cast::<Mapping>()).vmas += 1 };
}

unsafe extern "C" fn close(vma: *mut b::vm_area_struct) {
    let mut registry = MAPPINGS.lock();
    unsafe {
        let entry = (*vma).vm_private_data.cast::<Mapping>();
        (*entry).vmas -= 1;
        if (*entry).vmas == 0 && (*entry).revoked {
            unlink(&mut registry, entry);
        }
    }
}

unsafe extern "C" fn fault(fault: *mut b::vm_fault) -> b::vm_fault_t {
    let _registry = MAPPINGS.lock();
    unsafe {
        let input = (*fault).__bindgen_anon_1;
        let entry = &*(*input.vma).vm_private_data.cast::<Mapping>();
        if entry.revoked || !admitted(entry.minor, entry.generation) {
            return SIGBUS;
        }
        if let Some(result) = super::rmapi_sleep_io::state(entry.minor, entry.generation).fault() {
            return result;
        }
        let Some(offset) = (input.pgoff as u64).checked_sub(entry.pgoff)
            .and_then(|page| page.checked_mul(PAGE_SIZE)).filter(|&offset| offset < entry.bytes)
        else {
            return SIGBUS;
        };
        let Some(physical) = entry.scatter.physical_at(offset) else {
            return SIGBUS;
        };
        b::vmf_insert_pfn_prot(
            input.vma, input.address, (physical >> PAGE_SHIFT) as usize, (*input.vma).vm_page_prot,
        )
    }
}

static mut OPS: b::vm_operations_struct = b::vm_operations_struct {
    open: Some(open), close: Some(close), fault: Some(fault),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
