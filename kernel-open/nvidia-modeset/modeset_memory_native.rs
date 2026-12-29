// SPDX-License-Identifier: MIT

//! NVKMS framebuffer memory, RM handles, and DMA-backed page lifetime.

#[path = "../../kernel-open/nvidia/kms_pages.rs"]
mod kms_pages;
#[path = "../../kernel-open/nvidia/page_cache.rs"]
mod page_cache;
#[cfg(target_arch = "aarch64")]
#[path = "../../kernel-open/nvidia/arm64_page_protection.rs"]
mod arm64_page_protection;
use kms_pages::KmsPages;
use page_cache::PageCache;

unsafe extern "Rust" {
    fn nv_rs_rmapi_register_offscreen_pages(
        client: u32, device: u32, handle: u32, gpu: u32, source: &[*mut bindings::page],
    ) -> Result<(), i32>;
    fn nv_rs_rmapi_register_kms_pages(
        client: u32, device: u32, handle: u32, gpu: u32, pages: &[*mut bindings::page],
    ) -> Result<u64, i32>;
    safe fn nv_rs_modeset_scanout_slot_busy(gpu: u32, client: u32, slot: u16) -> bool;
    safe fn nv_rs_modeset_track_vram(gpu: u32, client: u32, identity: (u32, u64), slot: u16, token: u64) -> bool;
    fn nv_rs_modeset_retire_vram(gpu: u32, token: u64, confirmed: bool);
    fn nv_rs_modeset_import_rm_file(
        client: u32,
        file: &kernel::fs::LocalFile,
        parent: u32,
        handle: u32,
    ) -> Result<u32, i32>;
    fn nv_rs_modeset_pin_system_pages(client: u32, memory: u32) -> Result<KmsPages, i32>;
    fn nv_rs_modeset_unpin_system_pages(pin: &KmsPages);
}

use super::session::{kms_display_bind_ctxdma, Display};
use core::{
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicPtr, AtomicU32, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox, KVVec},
    bindings,
};

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENOENT: i32 = -(bindings::ENOENT as i32);
const DEVICE: u32 = 0x0008_0001;
const SUBDEVICE: u32 = 0x0008_0002;
const MEMORY_BASE: u32 = 0x0009_0000;
const CONTEXT_BASE: u32 = 0x000a_0000;
const RM_VIDMEM: u32 = 0x0040;
const RM_EXPORT: u32 = 0x0000_3d05;
const PAGE: u64 = bindings::PAGE_SIZE as u64;
const NO_SCANOUT: u32 = 1;
const FORCE_SYSMEM: u32 = 1 << 31;

unsafe extern "C" {
    fn nv_rs_rmapi_register_external_sgt(
        client: u32, device: u32, handle: u32, gpu: u32,
        table: *const bindings::sg_table, size: u64,
        release: Option<unsafe extern "C" fn(*mut c_void)>, private: *mut c_void,
        owner: *mut bindings::module,
    ) -> i32;
    fn kms_next_handle() -> u64;
    fn nv_rs_modeset_max_alloc_mb() -> u32;
    fn kms_rm_alloc_sized(
        client: u32,
        parent: u32,
        handle: u32,
        class: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
    fn kms_rm_control(
        client: u32,
        parent: u32,
        command: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
    fn kms_rm_free(client: u32, parent: u32, handle: u32) -> bool;
    fn nv_rs_modeset_vram_alloc(
        gpu: u32,
        size: u64,
        alignment: u64,
        flags: u32,
        reply: *mut Vram,
    ) -> i32;
    fn nv_rs_modeset_vram_free(gpu: u32, token: u64);
    fn nv_rs_modeset_query_rm_mem(client: u32, handle: u32, info: *mut Vram) -> i32;
    fn nv_rs_modeset_vram_bar1_info(gpu: u32, offset: u64, size: u64, address: *mut u64) -> i32;
    fn vmap(pages: *mut *mut bindings::page, count: u32, flags: usize, prot: bindings::pgprot_t) -> *mut c_void;
    fn vunmap(address: *const c_void);
}

unsafe extern "Rust" {
    fn nv_rs_modeset_gsp_register_mem(
        gpu: u32,
        client: u32,
        device: u32,
        memory: u32,
        class: u32,
        address: u64,
        size: u64,
        kind: u32,
        flags: u32,
    ) -> u32;
    fn nv_rs_modeset_gsp_alloc_ctxdma(
        gpu: u32,
        client: u32,
        device: u32,
        subdevice: u32,
        context: u32,
        memory: u32,
        flags: u32,
        offset: u64,
        limit: u64,
    ) -> u32;
}

#[repr(C)]
pub(super) struct Memory {
    handle_id: u64,
    size: u64,
    page_count: u32,
    pub(super) block_linear: u8,
    compressible: u8,
    pub(super) is_vidmem: u8,
    no_scanout: u8,
    pub(super) vram_offset: u64,
    vram_token: u64,
    bar1_phys: u64,
    rm_mem_handle: u32,
    pub(super) rm_ctxdma_handle: u32,
    pages: *mut *mut bindings::page,
    cpu_cache: PageCache,
    bar1_gate: AtomicU32,
    // DRM caches its vmap here; the final release owns the mapping.
    kmap_addr: AtomicPtr<c_void>,
    refcount: AtomicU32,
    // Private tail, beyond the shared DRM prefix. An imported handle may
    // request video memory before RM has actually supplied an offset.
    pub(super) vram_resolved: bool,
    // A failed bind must leave rm_ctxdma_handle at zero, even if the
    // subsequent FREE failed. Carry its outcome through C9 direct scanout.
    context_unconfirmed: bool,
}

impl Memory {
    fn new(handle_id: u64, size: u64, block_linear: u8, _compressible: u8) -> Option<Self> {
        let page_count = u32::try_from(size / PAGE).ok()?;
        Some(Self {
            handle_id,
            size,
            page_count,
            block_linear,
            // All three allocators supply uncompressed backing, even when tiled.
            compressible: 0,
            is_vidmem: 0,
            no_scanout: 0,
            vram_offset: 0,
            vram_token: 0,
            bar1_phys: 0,
            rm_mem_handle: 0,
            rm_ctxdma_handle: 0,
            pages: ptr::null_mut(),
            cpu_cache: PageCache::Cached,
            bar1_gate: AtomicU32::new(0),
            kmap_addr: AtomicPtr::new(ptr::null_mut()),
            refcount: AtomicU32::new(1),
            vram_resolved: false,
            context_unconfirmed: false,
        })
    }
}

#[repr(C)]
#[derive(Default)]
struct Vram {
    offset: u64,
    bar1: u64,
    size: u64,
    token: u64,
    kind: u8,
    bar1_mappable: u8,
    pad: [u8; 6],
}

#[repr(C)]
struct RmAlloc {
    owner: u32,
    reserved: u32,
    flags: u32,
    padding: [u32; 3],
    attributes: u32,
    attributes2: u32,
    pte_kind: u32,
    before_size: [u32; 7],
    size: u64,
    alignment: u64,
    offset: u64,
    tail: [u8; 40],
}

const _: () = {
    assert!(size_of::<RmAlloc>() == 128);
    assert!(core::mem::offset_of!(RmAlloc, attributes2) == 0x1c);
    assert!(core::mem::offset_of!(RmAlloc, pte_kind) == 0x20);
    assert!(core::mem::offset_of!(RmAlloc, size) == 0x40);
    assert!(core::mem::offset_of!(RmAlloc, offset) == 0x50);
    assert!(size_of::<Vram>() == 40);
};
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<Memory>() == 88);
    assert!(core::mem::offset_of!(Memory, pages) == 56);
    assert!(core::mem::offset_of!(Memory, bar1_gate) == 68);
    assert!(core::mem::offset_of!(Memory, kmap_addr) == 72);
};

struct Pages(KVVec<*mut bindings::page>);

impl Pages {
    fn allocate(count: usize, contiguous: bool) -> Option<Self> {
        let mut allocated = Self(KVVec::with_capacity(count, GFP_KERNEL).ok()?);
        allocated
            .0
            .resize(count, ptr::null_mut(), GFP_KERNEL)
            .ok()?;
        // Prefer one physical span for a kernel client's scanout. An IOMMU
        // can still provide a single DMA segment if this allocation fails.
        let order = usize::BITS - count.saturating_sub(1).leading_zeros();
        if contiguous && order != 0 && order <= bindings::MAX_PAGE_ORDER {
            // SAFETY: No pages have escaped. Split the exclusive allocation
            // into order-zero pages and return its unused tail immediately.
            unsafe {
                let head = bindings::alloc_pages_noprof(
                    bindings::GFP_KERNEL | bindings::__GFP_ZERO | bindings::__GFP_NOWARN, order,
                );
                if !head.is_null() {
                    bindings::split_page(head, order);
                    for (i, slot) in allocated.0.iter_mut().enumerate() {
                        *slot = head.add(i);
                    }
                    for i in count..1usize << order {
                        bindings::__free_pages(head.add(i), 0);
                    }
                    return Some(allocated);
                }
            }
        }
        for slot in allocated.0.iter_mut() {
            let page = unsafe {
                bindings::alloc_pages_noprof(bindings::GFP_KERNEL | bindings::__GFP_ZERO, 0)
            };
            if page.is_null() {
                return None;
            }
            *slot = page;
        }
        Some(allocated)
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        for &page in self.0.iter() {
            if !page.is_null() {
                unsafe { bindings::__free_pages(page, 0) };
            }
        }
    }
}

enum Backing {
    Local(Pages),
    Imported(ImportedPages),
}

struct ImportedPages(KmsPages);

impl Drop for ImportedPages {
    fn drop(&mut self) {
        // SAFETY: Release the unique pin through RM after the last GEM mapping is gone.
        unsafe { nv_rs_modeset_unpin_system_pages(&self.0) };
    }
}

pub(super) struct Entry {
    next: *mut Entry,
    memory: Memory,
    _pages: Option<Backing>,
    token: u64,
}

impl Entry {
    fn allocate(memory: Memory, pages: Option<Pages>) -> Option<KBox<Self>> {
        KBox::new(
            Self {
                next: ptr::null_mut(),
                memory,
                _pages: pages.map(Backing::Local),
                token: 0,
            },
            GFP_KERNEL,
        )
        .ok()
    }

    pub(super) fn destroy(self: KBox<Self>, display: &Display) {
        // Drop the PAT reservation before the VRAM can be reused.
        self.unmap();
        self.release_gpu(display);
    }

    pub(super) fn unmap(&self) {
        let memory = &self.memory;
        let address = memory.kmap_addr.swap(core::ptr::null_mut(), Ordering::AcqRel);
        unsafe {
            if !address.is_null() {
                if memory.is_vidmem != 0 {
                    bindings::iounmap(address);
                } else {
                    vunmap(address);
                }
            }
        }
    }

    pub(super) fn release_gpu(&self, display: &Display) {
        release_scanout(display, &self.memory);
    }
}

fn release_scanout(display: &Display, memory: &Memory) {
    let mut confirmed = !memory.context_unconfirmed;
    // SAFETY: Each handle belongs to this entry. A 0x0040 RM allocation
    // has no separate token. A host registration owns the DMA mapping,
    // so preserve it for root teardown if the context may still use it.
    unsafe {
        for handle in [memory.rm_ctxdma_handle, memory.rm_mem_handle] {
            if !confirmed && memory.is_vidmem == 0 {
                break;
            }
            if handle != 0 {
                confirmed &= display.h_client != 0 && kms_rm_free(display.h_client, DEVICE, handle);
            }
        }
        if memory.vram_token != 0 {
            nv_rs_modeset_retire_vram(display.gpu_id, memory.vram_token, confirmed);
        }
    }
}

// Handles use only the low 16 bits of the sequence. On wrap, skip slots
// whose memory object or ContextDma might still be bound to this client.
fn next_handle(display: &Display) -> Option<u64> {
    for _ in 0..=u16::MAX {
        // SAFETY: kms_next_handle only advances the global atomic counter.
        let id = unsafe { kms_next_handle() };
        if id <= u64::from(u16::MAX)
            || !nv_rs_modeset_scanout_slot_busy(display.gpu_id, display.h_client, id as u16)
        {
            return Some(id);
        }
    }
    None
}

pub(super) struct Inventory {
    head: *mut Entry,
    bar1_mask: u32,
}

impl Inventory {
    pub(super) const fn new() -> Self {
        Self {
            head: ptr::null_mut(),
            bar1_mask: 0,
        }
    }

    fn find(&self, mut predicate: impl FnMut(&Entry) -> bool) -> *mut Entry {
        let mut cursor = self.head;
        while let Some(entry) = unsafe { cursor.as_ref() } {
            if predicate(entry) {
                return cursor;
            }
            cursor = entry.next;
        }
        ptr::null_mut()
    }

    // KMS_LOCK serializes changes to the inventory and suspend reasons.
    // The CPU pin count shares a word with these reasons so a concurrent DRM
    // fault cannot slip between the pin check and closing admission.
    #[cfg(nv_rs_modeset_unified)]
    pub(super) fn bar1_op(&mut self, op: u32) -> Result<bool, i32> {
        const SYSTEM: u32 = 1;
        const RUNTIME: u32 = 2;
        const LOST: u32 = 4;
        const CPU_PINS: u32 = !(SYSTEM | RUNTIME | LOST);
        let previous = self.bar1_mask;
        let next = match op {
            0 | 1 => previous | SYSTEM,
            5 | 6 => previous | RUNTIME,
            2 => previous & !SYSTEM,
            7 => previous & !RUNTIME,
            3 => previous | LOST,
            _ => return Err(EINVAL),
        };
        let update = |mask: u32| {
            self.find(|entry| {
                entry.memory.is_vidmem != 0 && entry.memory.bar1_gate
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                        if mask & !previous & (SYSTEM | RUNTIME) != 0
                            && old & CPU_PINS != 0
                        {
                            None
                        } else {
                            Some((old & CPU_PINS) | mask)
                        }
                    }).is_err()
            })
        };
        if !update(next).is_null() {
            update(previous);
            return Err(-(bindings::EBUSY as i32));
        }
        self.bar1_mask = next;
        Ok(next != 0)
    }

    pub(super) fn insert(&mut self, mut entry: KBox<Entry>) -> *mut Memory {
        if entry.memory.is_vidmem != 0 {
            entry.memory.bar1_gate.store(self.bar1_mask, Ordering::Release);
        }
        entry.next = self.head;
        let raw = KBox::into_raw(entry);
        self.head = raw;
        unsafe { &raw mut (*raw).memory }
    }

    // The KMS mutex covers list mutation and imported handle reference counts.
    pub(super) fn take_reference(&mut self, memory: *mut Memory) -> Option<KBox<Entry>> {
        let mut link = &raw mut self.head;
        loop {
            let raw = unsafe { link.read() };
            if raw.is_null() {
                return None;
            }
            let entry = unsafe { &*raw };
            if ptr::eq(&raw const entry.memory, memory) {
                let count = entry.memory.refcount.load(Ordering::Relaxed);
                if count > 1 {
                    entry
                        .memory
                        .refcount
                        .store(count.wrapping_sub(1), Ordering::Relaxed);
                    return None;
                }
                unsafe {
                    link.write(entry.next);
                    return Some(KBox::from_raw(raw));
                }
            }
            link = unsafe { &raw mut (*raw).next };
        }
    }

    // A token import can share this entry with multiple GEMs. Move it
    // exactly once, without consuming any of their references.
    pub(super) fn detach_pages(&mut self, memory: *mut Memory) -> Option<KBox<Entry>> {
        let mut link = &raw mut self.head;
        unsafe {
            while let Some(entry) = (*link).as_ref() {
                let raw = *link;
                if ptr::eq(&entry.memory, memory) && entry._pages.is_some() {
                    *link = entry.next;
                    return Some(KBox::from_raw(raw));
                }
                link = &raw mut (*raw).next;
            }
        }
        None
    }

    pub(super) fn close(&mut self, display: &Display) {
        while let Some(raw) = core::ptr::NonNull::new(self.head) {
            let entry = unsafe { KBox::from_raw(raw.as_ptr()) };
            self.head = entry.next;
            entry.destroy(display);
        }
    }

    pub(super) fn import(&self, token: u64) -> *mut Memory {
        if token == 0 {
            return ptr::null_mut();
        }
        let raw = self.find(|entry| entry.token == token);
        let Some(entry) = (unsafe { raw.as_ref() }) else {
            return ptr::null_mut();
        };
        let Some(next) = entry.memory.refcount.load(Ordering::Relaxed).checked_add(1) else {
            return ptr::null_mut();
        };
        entry.memory.refcount.store(next, Ordering::Relaxed);
        unsafe { &raw mut (*raw).memory }
    }

    pub(super) fn export(&mut self, memory: *mut Memory) -> Result<u64, i32> {
        let raw = self.find(|entry| ptr::eq(&raw const entry.memory, memory));
        if raw.is_null() {
            return Err(ENOENT);
        }
        if unsafe { (*raw).token } == 0 {
            loop {
                let token = unsafe { bindings::get_random_u64() };
                if token != 0 && self.find(|entry| entry.token == token).is_null() {
                    unsafe { (*raw).token = token };
                    break;
                }
            }
        }
        Ok(unsafe { (*raw).token })
    }
}

fn align_size(size: u64) -> Option<u64> {
    Some(size.checked_add(PAGE - 1)? & !(PAGE - 1)).filter(|size| *size != 0)
}

fn control<T>(display: &Display, command: u32, reply: &mut T) -> u32 {
    unsafe {
        kms_rm_control(
            display.h_client,
            display.h_client,
            command,
            ptr::from_mut(reply).cast(),
            size_of::<T>() as u32,
        )
    }
}

fn attach_ctxdma(display: &Display, memory: &mut Memory) -> bool {
    let context = CONTEXT_BASE + (memory.handle_id & 0xffff) as u32;
    let client = display.h_client;
    if unsafe {
        nv_rs_modeset_gsp_alloc_ctxdma(
            display.gpu_id,
            client,
            DEVICE,
            SUBDEVICE,
            context,
            memory.rm_mem_handle,
            0,
            0,
            memory.size - 1,
        )
    } != 0
    {
        return false;
    }
    if !unsafe { kms_display_bind_ctxdma(display, context) } {
        memory.context_unconfirmed = !unsafe { kms_rm_free(client, DEVICE, context) };
        return false;
    }
    memory.rm_ctxdma_handle = context;
    true
}

fn register_scanout(display: &Display, memory: &mut Memory, kind: u32) -> bool {
    let handle = MEMORY_BASE + (memory.handle_id & 0xffff) as u32;
    if unsafe {
        nv_rs_modeset_gsp_register_mem(
            display.gpu_id,
            display.h_client,
            DEVICE,
            handle,
            RM_VIDMEM,
            memory.vram_offset,
            memory.size,
            kind,
            0,
        )
    } != 0
    {
        return false;
    }
    memory.rm_mem_handle = handle;
    attach_ctxdma(display, memory)
}

fn alloc_rm(
    display: &Display,
    size: u64,
    tiled: u8,
    compressible: u8,
) -> Result<Option<Memory>, ()> {
    let handle_id = next_handle(display).ok_or(())?;
    let handle = MEMORY_BASE + (handle_id & 0xffff) as u32;
    let kind = if tiled == 0 {
        0
    } else {
        u32::from(display.caps.generic_page_kind)
    };
    let mut packet = RmAlloc {
        owner: 0x4b4d_5300,
        reserved: 0,
        flags: 0,
        padding: [0; 3],
        attributes: 2 << 27, // Contiguous video memory, automatic page size.
        attributes2: 2 << 2, // GPU_CACHEABLE_NO
        pte_kind: kind,
        before_size: [0; 7],
        size,
        alignment: 65536,
        offset: 0,
        tail: [0; 40],
    };
    let client = display.h_client;
    if unsafe {
        kms_rm_alloc_sized(
            client,
            DEVICE,
            handle,
            RM_VIDMEM,
            (&raw mut packet).cast(),
            128,
        )
    } != 0
    {
        return Ok(None);
    }
    let size = packet.size.max(size);
    let mut info = Vram::default();
    let bar1 = if unsafe { nv_rs_modeset_query_rm_mem(client, handle, &mut info) } == 0
        && info.bar1 != 0
    {
        info.bar1
    } else {
        let mut address = 0;
        if unsafe {
            nv_rs_modeset_vram_bar1_info(display.gpu_id, packet.offset, size, &mut address)
        } != 0
        {
            address = 0;
        }
        address
    };
    let Some(mut memory) = Memory::new(handle_id, size, tiled, compressible).filter(|_| bar1 != 0)
    else {
        unsafe { kms_rm_free(client, DEVICE, handle) };
        return Ok(None);
    };
    memory.is_vidmem = 1;
    memory.vram_offset = packet.offset;
    memory.vram_resolved = true;
    memory.bar1_phys = bar1;
    memory.rm_mem_handle = handle;
    if !register_scanout(display, &mut memory, kind) && display.caps.window_channel_class < 0xc97e {
        unsafe { kms_rm_free(client, DEVICE, handle) };
        return Err(());
    }
    Ok(Some(memory))
}

fn alloc_vram(
    display: &Display,
    size: u64,
    tiled: u8,
    compressible: u8,
) -> Result<Option<Memory>, ()> {
    let handle_id = next_handle(display).ok_or(())?;
    let mut vram = Vram::default();
    let flags = if tiled == 0 { 1 } else { 3 };
    let gpu = display.gpu_id;
    if unsafe { nv_rs_modeset_vram_alloc(gpu, size, 65536, flags, &mut vram) } != 0 {
        return Ok(None);
    }
    let Some(mut memory) =
        Memory::new(handle_id, vram.size, tiled, compressible)
            .filter(|mem| mem.size >= size)
    else {
        unsafe { nv_rs_modeset_vram_free(gpu, vram.token) };
        return Ok(None);
    };
    memory.is_vidmem = 1;
    // Reserve the core's retention record before any RM registration.
    if !nv_rs_modeset_track_vram(gpu, display.h_client, display.identity, handle_id as u16, vram.token) {
        // SAFETY: no object has been registered yet, so this token is exclusively ours.
        unsafe { nv_rs_modeset_vram_free(gpu, vram.token) };
        return Err(());
    }
    memory.vram_offset = vram.offset;
    memory.vram_resolved = true;
    memory.vram_token = vram.token;
    memory.bar1_phys = vram.bar1;
    if display.rm_disp_ready
        && display.h_client != 0
        && !register_scanout(display, &mut memory, u32::from(vram.kind))
        && display.caps.window_channel_class < 0xc97e
    {
        release_scanout(display, &memory);
        return Err(());
    }
    Ok(Some(memory))
}

// Pre-C97E scanout requires a bound context DMA even for a kernel
// client's host pages. RM retains its own pins and DMA map until FREE.
fn attach_host_scanout(display: &Display, memory: &mut Memory, pages: &Pages) -> bool {
    let Some(id) = next_handle(display) else { return false };
    let handle = MEMORY_BASE + (id & 0xffff) as u32;
    let client = display.h_client;
    // SAFETY: Pages owns the complete initialized allocation. RM pins the
    // pages independently before the GSP sees the contiguous DMA range.
    let Ok(base) = (unsafe { nv_rs_rmapi_register_kms_pages(
        client, DEVICE, handle, display.gpu_id, &pages.0,
    ) }) else { return false };
    memory.handle_id = id;
    memory.rm_mem_handle = handle;
    // SAFETY: The registration above holds this range until the final
    // confirmed RM release. Never publish an unbound pre-C97E surface.
    let status = unsafe { nv_rs_modeset_gsp_register_mem(
        display.gpu_id, client, DEVICE, handle, 0x003e, base, memory.size, 0, 0,
    ) };
    if status != 0 || !attach_ctxdma(display, memory) {
        release_scanout(display, memory);
        return false;
    }
    true
}

pub(super) fn allocate(
    display: &Display,
    size: u64,
    tiled: u8,
    compressible: u8,
    flags: u32,
    publish: impl FnOnce(KBox<Entry>) -> *mut Memory,
) -> *mut Memory {
    let Some(size) = align_size(size) else {
        return ptr::null_mut();
    };
    if size > u64::from(unsafe { nv_rs_modeset_max_alloc_mb() }) << 20 {
        return ptr::null_mut();
    }
    let Some(initial) = Memory::new(0, size, tiled, compressible) else {
        return ptr::null_mut();
    };
    let Some(mut entry) = Entry::allocate(initial, None) else {
        return ptr::null_mut();
    };
    if display.caps.bar1_phys != 0 && flags & (NO_SCANOUT | FORCE_SYSMEM) == 0 {
        if display.rm_disp_ready && display.h_client != 0 {
            match alloc_rm(display, size, tiled, compressible) {
                Ok(Some(memory)) => {
                    entry.memory = memory;
                    return publish(entry);
                }
                Ok(None) => {}
                Err(()) => return ptr::null_mut(),
            }
        }
        if display.rm_open {
            match alloc_vram(display, size, tiled, compressible) {
                Ok(Some(memory)) => {
                    entry.memory = memory;
                    return publish(entry);
                }
                Ok(None) => {}
                Err(()) => return ptr::null_mut(),
            }
        }
    }

    let Some(mut pages) = Pages::allocate(entry.memory.page_count as usize, flags & FORCE_SYSMEM != 0) else {
        return ptr::null_mut();
    };
    entry.memory.pages = pages.0.as_mut_ptr();
    entry.memory.handle_id = unsafe { kms_next_handle() };
    entry.memory.no_scanout = u8::from(flags & NO_SCANOUT != 0);
    // Offscreen allocations need no display channel. Try to retain an RM
    // descriptor, but keep the allocation usable if registration fails.
    if entry.memory.no_scanout != 0 && display.h_client != 0 {
        if let Ok(handle) = register_offscreen(display, &pages.0) {
            entry.memory.rm_mem_handle = handle;
        }
    }
    if flags & FORCE_SYSMEM != 0 && entry.memory.no_scanout == 0
        && display.rm_disp_ready && display.h_client != 0
        && (1..0xc97e).contains(&display.caps.window_channel_class)
        && !attach_host_scanout(display, &mut entry.memory, &pages)
    {
        return ptr::null_mut();
    }
    entry._pages = Some(Backing::Local(pages));
    publish(entry)
}

pub(super) fn import_fd(
    display: &Display,
    fd: u32,
    size: u64,
    vidmem: u8,
    publish: impl FnOnce(KBox<Entry>) -> *mut Memory,
) -> *mut Memory {
    let Ok(file) = kernel::fs::LocalFile::fget(fd) else { return ptr::null_mut() };
    import_file(display, &file, size, vidmem, true, publish)
}

pub(super) fn import_file(
    display: &Display,
    file: &kernel::fs::LocalFile,
    size: u64,
    vidmem: u8,
    scanout: bool,
    publish: impl FnOnce(KBox<Entry>) -> *mut Memory,
) -> *mut Memory {
    if display.h_client == 0 {
        return ptr::null_mut();
    }
    let Some(size) = align_size(size) else {
        return ptr::null_mut();
    };
    let Some(id) = next_handle(display) else { return ptr::null_mut() };
    let handle = MEMORY_BASE.wrapping_add((id & 0xffff) as u32);
    let Some(mut memory) = Memory::new(id, size, 0, 0) else {
        return ptr::null_mut();
    };
    // SAFETY: the file is pinned across this synchronous RM call.
    let Ok(handle) = (unsafe {
        nv_rs_modeset_import_rm_file(display.h_client, file, DEVICE, handle)
    }) else { return ptr::null_mut() };
    memory.is_vidmem = u8::from(vidmem != 0);
    memory.rm_mem_handle = handle;
    let Some(mut entry) = Entry::allocate(memory, None) else {
        unsafe { kms_rm_free(display.h_client, DEVICE, handle) };
        return ptr::null_mut();
    };
    let mut info = Vram::default();
    let query = unsafe { nv_rs_modeset_query_rm_mem(display.h_client, handle, &mut info) };
    if query == 0 {
        let Some(mut imported) =
            Memory::new(id, info.size, u8::from(info.kind != 0), 0).filter(|_| info.size >= size)
        else {
            entry.destroy(display);
            return ptr::null_mut();
        };
        imported.is_vidmem = 1;
        imported.vram_offset = info.offset;
        imported.vram_resolved = true;
        imported.bar1_phys = info.bar1;
        imported.rm_mem_handle = handle;
        entry.memory = imported;
        if scanout && display.rm_disp_ready
            && !attach_ctxdma(display, &mut entry.memory)
            && display.caps.window_channel_class < 0xc97e
        {
            entry.destroy(display);
            return ptr::null_mut();
        }
    } else if query == -(bindings::ENODEV as i32) {
        entry.memory.is_vidmem = 0;
        match unsafe { nv_rs_modeset_pin_system_pages(display.h_client, handle) } {
            Ok(pin) => {
                let owned = ImportedPages(pin);
                let pin = &owned.0;
                let bytes = u64::from(pin.count) * PAGE;
                if bytes < size {
                    entry.destroy(display);
                    return ptr::null_mut();
                }
                entry.memory.size = bytes;
                entry.memory.page_count = pin.count;
                entry.memory.pages = pin.pages;
                entry.memory.cpu_cache = pin.cache;
                entry._pages = Some(Backing::Imported(owned));
            }
            Err(rc) if rc == -(bindings::ENOMEM as i32) || rc == -(bindings::EBUSY as i32) => {
                entry.destroy(display);
                return ptr::null_mut();
            }
            // The handle remains available for RM operations without CPU pages.
            Err(_) => {}
        }
    }
    publish(entry)
}

#[cfg(nv_rs_modeset_unified)]
mod semaphore {
    use super::*;
// PAGE_KERNEL on x86-64, including the boot-time encryption and PTE masks.
#[cfg(target_arch = "x86_64")]
fn kernel_page_protection() -> bindings::pgprot_t {
    const FLAGS: usize = (1 << bindings::_PAGE_BIT_PRESENT)
        | (1 << bindings::_PAGE_BIT_RW)
        | (1 << bindings::_PAGE_BIT_ACCESSED)
        | (1 << bindings::_PAGE_BIT_DIRTY)
        | (1 << bindings::_PAGE_BIT_NX)
        | (1 << bindings::_PAGE_BIT_GLOBAL);
    bindings::pgprot_t {
        // SAFETY: Both architecture masks are initialized before module load.
        pgprot: unsafe {
            (FLAGS | (ptr::read_volatile(&raw const bindings::sme_me_mask) as usize))
                & ptr::read_volatile(&raw const bindings::__default_kernel_pte_mask)
        },
    }
}

#[cfg(target_arch = "aarch64")]
use arm64_page_protection::kernel_page as kernel_page_protection;

#[cfg(target_arch = "x86_64")]
unsafe fn io_map_wc(physical: u64, size: usize) -> *mut c_void {
    // SAFETY: The caller owns the static BAR1 aperture for this range.
    unsafe { bindings::ioremap_wc(physical, size) }
}

#[cfg(target_arch = "aarch64")]
use arm64_page_protection::ioremap_wc as io_map_wc;


    pub(crate) struct SemaphoreMap {
        display: *const Display,
        entry: Option<KBox<Entry>>,
        pub(crate) address: *mut u8,
    }

    impl SemaphoreMap {
        pub(crate) fn uses_bar1(&self) -> bool {
            self.entry.as_ref().is_some_and(|entry| entry.memory.is_vidmem != 0)
        }

        /// # Safety
        /// The standalone device reference must outlive this mapping. The
        /// caller validated both the 8-byte alignment and 96-byte extent.
        pub(crate) unsafe fn import(
            display: &Display, file: &kernel::fs::LocalFile, size: u64, offset: u64,
        ) -> Result<Self, i32> {
            let mut mapping = Self { display, entry: None, address: ptr::null_mut() };
            import_file(display, file, size, 0, false, |mut entry| {
                let memory = &raw mut entry.memory;
                mapping.entry = Some(entry);
                memory
            });
            let memory = &mapping.entry.as_ref().ok_or(EINVAL)?.memory;
            if offset.checked_add(96).is_none_or(|end| end > memory.size) {
                return Err(EINVAL);
            }
            // SAFETY: Entry pins the imported pages or static BAR1 range.
            // The final release unmaps it after unlinking from all workers.
            let address = unsafe {
                if memory.is_vidmem != 0 && memory.bar1_phys != 0 {
                    io_map_wc(memory.bar1_phys, memory.size as usize)
                } else if memory.is_vidmem == 0 && !memory.pages.is_null() {
                    const VM_MAP: usize = 4;
                    vmap(memory.pages, memory.page_count, VM_MAP, memory.cpu_cache.apply(kernel_page_protection()))
                } else {
                    ptr::null_mut()
                }
            };
            if address.is_null() {
                return Err(EINVAL);
            }
            memory.kmap_addr.store(address, Ordering::Release);
            mapping.address = address.cast::<u8>().wrapping_add(offset as usize);
            Ok(mapping)
        }
    }

    impl Drop for SemaphoreMap {
        fn drop(&mut self) {
            if let Some(entry) = self.entry.take() {
                // SAFETY: Standalone close unlinks all controls and drains
                // the worker before dropping the associated device reference.
                entry.destroy(unsafe { &*self.display });
            }
        }
    }
}

#[cfg(nv_rs_modeset_unified)]
pub(crate) use semaphore::SemaphoreMap;

fn register_offscreen(display: &Display, pages: &[*mut bindings::page]) -> Result<u32, i32> {
    let id = next_handle(display).ok_or(-(bindings::ENOMEM as i32))?;
    let handle = MEMORY_BASE + (id as u32 & 0xffff);
    // SAFETY: The allocation or the caller's KMS reference pins all pages
    // until RM holds its own references. No RM locks are held here.
    unsafe {
        nv_rs_rmapi_register_offscreen_pages(display.h_client, DEVICE, handle, display.gpu_id, pages)?;
    }
    Ok(handle)
}

pub(super) fn export_fd(display: &Display, memory: &Memory, fd: u32) -> i32 {
    if display.h_client == 0 {
        return 0;
    }
    let temporary = memory.rm_mem_handle == 0;
    let handle = if temporary {
        if memory.is_vidmem != 0 || memory.pages.is_null() || memory.page_count == 0
            || memory.size != u64::from(memory.page_count) * PAGE
        {
            return EINVAL;
        }
        // SAFETY: A live KMS reference pins the complete page array.
        let pages = unsafe { core::slice::from_raw_parts(memory.pages, memory.page_count as usize) };
        match register_offscreen(display, pages) {
            Ok(handle) => handle,
            Err(error) => return error,
        }
    } else {
        memory.rm_mem_handle
    };
    let mut packet = [1, DEVICE, DEVICE, handle, fd, 0];
    let status = control(display, RM_EXPORT, &mut packet);
    if temporary {
        // SAFETY: On success the fd holds an independent reference. An
        // unconfirmed free stays registered and next_handle skips its slot.
        unsafe { kms_rm_free(display.h_client, DEVICE, handle) };
    }
    if status == 0 { 0 } else { EINVAL }
}

pub(super) struct ExternalRelease {
    pub(super) callback: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(super) private: *mut c_void,
    pub(super) owner: *mut bindings::module,
}

impl Drop for ExternalRelease {
    fn drop(&mut self) {
        unsafe {
            if let Some(release) = self.callback {
                release(self.private);
            }
            if !self.owner.is_null() {
                bindings::module_put(self.owner);
            }
        }
    }
}

pub(super) fn export_external_sgt(
    display: &Display, table: *const bindings::sg_table, size: u64, fd: u32, release: ExternalRelease,
) -> i32 {
    if display.h_client == 0 || table.is_null() || size == 0 || size & (PAGE - 1) != 0 {
        return EINVAL;
    }
    let Some(id) = next_handle(display) else { return -(bindings::ENOMEM as i32) };
    let handle = MEMORY_BASE + (id as u32 & 0xffff);
    let status = unsafe {
        nv_rs_rmapi_register_external_sgt(
            display.h_client, DEVICE, handle, display.gpu_id,
            table, size, release.callback, release.private, release.owner,
        )
    };
    if status != 0 {
        return status;
    }
    core::mem::forget(release);
    let mut packet = [1, DEVICE, DEVICE, handle, fd, 0];
    let status = control(display, RM_EXPORT, &mut packet);
    unsafe { kms_rm_free(display.h_client, DEVICE, handle) };
    if status == 0 { 0 } else { EINVAL }
}
