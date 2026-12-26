// SPDX-License-Identifier: MIT

//! Stock RM handle and UVM address exports of pinned VRAM.

#[cfg(nv_rs_unified)]
use crate::dmabuf_vram_abi as abi;
#[cfg(not(nv_rs_unified))]
#[path = "dmabuf_vram_abi.rs"]
mod abi;
use self::abi::{Batch, Extent, Pin, Table, MAX_EXTENTS, MAX_OBJECTS};
use super::{
    b, bar1_device, gpu_node, nv_rs_rmapi_gpu_operations, nv_rs_rmapi_operations,
    nv_rs_runtime_engines, Buffer, FileContext, NodeLock, EINVAL, EPERM, ERESTARTSYS,
    INVALID_ARGUMENT, MAX_GPUS,
};
use core::{ffi::c_void, ptr};
#[cfg(not(nv_rs_unified))]
use core::mem::MaybeUninit;

pub(super) const RM_EXPORT: u32 = 0xd9;
const EXPORT_BYTES: usize = 2608;
const HANDLES: usize = 36;
const OFFSETS: usize = 552;
const SIZES: usize = 1576;
const STATUS: usize = 2600;
const BATCH_LIMIT: usize = 128;
const PAGE_MASK: u64 = b::PAGE_SIZE as u64 - 1;
const INVALID_STATE: u32 = 0x40;
const NO_MEMORY: u32 = 0x51;
const NOT_SUPPORTED: u32 = 0x56;
#[cfg(not(nv_rs_unified))]
const BUFFER_TOO_SMALL: u32 = 0x02;

#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct Resolution {
    minor: u32,
    gpu: u32,
    owner: u64,
    ranges: u32,
    reserved: u32,
}

#[cfg(not(nv_rs_unified))]
#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    bar1_offset: u64,
    size: u64,
}

#[repr(C)]
pub(crate) struct Pending {
    pub(crate) buffer: *mut b::dma_buf,
    pub(crate) fd: i32,
}

impl Pending {
    pub(super) const fn new() -> Self {
        Self {
            buffer: ptr::null_mut(),
            fd: -1,
        }
    }

    fn reserve(&mut self, buffer: *mut b::dma_buf) -> i32 {
        if is_err(buffer) {
            return buffer as isize as i32;
        }
        let fd = unsafe { b::get_unused_fd_flags(b::O_CLOEXEC) };
        if fd < 0 {
            unsafe { b::dma_buf_put(buffer) };
        } else {
            self.buffer = buffer;
            self.fd = fd;
        }
        fd
    }

    pub(super) fn publish(&mut self) {
        if !self.buffer.is_null() {
            unsafe { b::fd_install(self.fd as u32, (*self.buffer).file) };
            self.buffer = ptr::null_mut();
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.buffer.is_null() {
            unsafe {
                b::put_unused_fd(self.fd as u32);
                b::dma_buf_put(self.buffer);
            }
        }
    }
}

unsafe extern "C" {
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_resolve_dmabuf_object(
        state: *mut c_void,
        owner: u64,
        control_owner: u64,
        admin: bool,
        client: u32,
        object: u32,
        offset: u64,
        size: u64,
        resolved: *mut Resolution,
        ranges: *mut Range,
        capacity: u32,
        pin: *mut Pin,
    ) -> u32;
    fn nv_rs_rmapi_dmabuf_unpin(state: *mut c_void, pin: *const Pin);
    fn nv_rs_dmabuf_export_bar1(device: *mut b::pci_dev, offset: u64, size: u64)
        -> *mut b::dma_buf;
    fn nv_rs_vram_export_create(batch: *const Batch) -> *mut b::dma_buf;
    fn nv_rs_vram_export_append(fd: i32, index: u32, batch: *const Batch) -> i32;
}

fn is_err(buffer: *mut b::dma_buf) -> bool {
    buffer.addr() >= usize::MAX - 4094
}

fn status(errno: i32) -> u32 {
    match errno.unsigned_abs() {
        b::ENOMEM => NO_MEMORY,
        b::EPERM | b::EACCES => 0x1b,
        b::ENODEV => INVALID_STATE,
        b::EOPNOTSUPP => NOT_SUPPORTED,
        _ => INVALID_ARGUMENT,
    }
}

struct Caller {
    owner: u64,
    control: u64,
    admin: bool,
    client: u32,
}

impl Caller {
    // The RMAPI lock protects the file's registered control owner.
    unsafe fn read(context: *mut FileContext, client: u32, _lock: &NodeLock) -> Self {
        unsafe {
            let target = (*context).control;
            let control = if target.is_null() {
                0
            } else {
                (*(*target).private_data.cast::<FileContext>()).owner
            };
            Self {
                owner: (*context).owner,
                control,
                admin: b::capable(b::CAP_SYS_ADMIN as i32),
                client,
            }
        }
    }
}

struct Object {
    handle: u32,
    offset: u64,
    size: u64,
}

struct ResolvedBatch<'lock> {
    lock: &'lock NodeLock,
    device: *mut b::pci_dev,
    owner: u64,
    gpu: u32,
    extents: Table<Extent>,
    pins: Table<Pin>,
    #[cfg(not(nv_rs_unified))]
    scratch: Table<Range>,
    transferred: bool,
}

impl<'lock> ResolvedBatch<'lock> {
    fn new(lock: &'lock NodeLock) -> Self {
        Self {
            lock,
            device: ptr::null_mut(),
            owner: 0,
            gpu: 0,
            extents: Table::new(),
            pins: Table::new(),
            #[cfg(not(nv_rs_unified))]
            scratch: Table::new(),
            transferred: false,
        }
    }

    fn resolve(&mut self, caller: &Caller, object: Object) -> Result<(), u32> {
        // Reserve before the RM pins the object so the pin can be recorded unconditionally.
        self.pins.reserve(1).map_err(|_| NO_MEMORY)?;
        #[cfg(nv_rs_unified)]
        let export = {
            use crate::rmapi_node::{resolve_export, ExportRequest, ExportResolution, Node};
            let request = ExportRequest {
                owner: caller.owner,
                control_owner: caller.control,
                admin: caller.admin,
                h_client: caller.client,
                h_memory: object.handle,
                offset: object.offset,
                size: object.size,
            };
            // NodeLock keeps the state initialized and exclusively borrowed.
            let node = unsafe { self.lock.state().cast::<Node>().as_mut() }.ok_or(INVALID_STATE)?;
            match resolve_export(node, request, MAX_EXTENTS as u32).map_err(|e| e.0)? {
                ExportResolution::Pinned(export) => export,
                ExportResolution::NeedCapacity(_) => return Err(NOT_SUPPORTED),
            }
        };
        #[cfg(nv_rs_unified)]
        let (pin, minor, owner, count) = (
            export.pin, export.gpu_minor as usize, export.client_owner, export.ranges.0.len(),
        );
        #[cfg(not(nv_rs_unified))]
        let (pin, minor, owner, count) = {
            let mut output = MaybeUninit::<Resolution>::uninit();
            let mut pin = MaybeUninit::<Pin>::uninit();
            let resolution = loop {
                let capacity = self.scratch.capacity().min(MAX_EXTENTS);
                let rc = unsafe {
                    nv_rs_rmapi_resolve_dmabuf_object(
                        self.lock.state().cast(),
                        caller.owner,
                        caller.control,
                        caller.admin,
                        caller.client,
                        object.handle,
                        object.offset,
                        object.size,
                        output.as_mut_ptr().cast(),
                        self.scratch.as_mut_ptr().cast(),
                        capacity as u32,
                        pin.as_mut_ptr(),
                    )
                };
                if rc == 0 {
                    break unsafe { output.assume_init_read() };
                }
                if rc != BUFFER_TOO_SMALL {
                    return Err(rc);
                }
                let needed = unsafe { (*output.as_ptr()).ranges } as usize;
                if needed <= capacity || needed > MAX_EXTENTS {
                    return Err(NOT_SUPPORTED);
                }
                self.scratch.reserve(needed).map_err(|_| NO_MEMORY)?;
            };
            let pin = unsafe { pin.assume_init() };
            (pin, resolution.minor as usize, resolution.owner, resolution.ranges as usize)
        };
        if self.pins.push_within_capacity(pin).is_err() {
            unsafe { nv_rs_rmapi_dmabuf_unpin(self.lock.state().cast(), &pin) };
            return Err(NO_MEMORY);
        }

        let deferred = abi::deferred(&pin);
        if self.pins.as_slice().first().is_some_and(|first| abi::deferred(first) != deferred) {
            return Err(INVALID_ARGUMENT);
        }
        if minor >= MAX_GPUS {
            return Err(INVALID_STATE);
        }
        let node = unsafe { &*gpu_node(minor) };
        if !node.live || node.pdev.is_null() {
            return Err(INVALID_STATE);
        }
        if node.pascal_userd_gpu && unsafe { nv_rs_runtime_engines() } {
            return Err(NOT_SUPPORTED);
        }
        if !self.device.is_null()
            && (self.device != node.pdev
                || self.gpu != pin.gpu
                || self.owner != owner)
        {
            return Err(INVALID_ARGUMENT);
        }
        if count == 0
            || count > MAX_EXTENTS.saturating_sub(self.extents.len())
        {
            return Err(NOT_SUPPORTED);
        }
        let bar = unsafe { &(*node.pdev).resource[crate::pci_adapter_native::GpuBar::Video.resource_index(node.pdev)] };
        let start = bar.start as u64;
        let length = (bar.end as u64)
            .checked_sub(start)
            .and_then(|n| n.checked_add(1))
            .ok_or(NOT_SUPPORTED)?;
        if start == 0 {
            return Err(NOT_SUPPORTED);
        }
        #[cfg(nv_rs_unified)]
        let ranges = export.ranges.0.as_slice();
        #[cfg(not(nv_rs_unified))]
        let ranges = {
            if count > self.scratch.capacity() {
                return Err(NOT_SUPPORTED);
            }
            unsafe { core::slice::from_raw_parts(self.scratch.as_ptr(), count) }
        };
        self.extents.reserve(count).map_err(|_| NO_MEMORY)?;
        for range in ranges {
            if range.size == 0
                || range.bar1_offset.checked_add(range.size).is_none()
                || (!deferred && (range.bar1_offset >= length || range.size > length - range.bar1_offset))
            {
                return Err(NOT_SUPPORTED);
            }
            let physical = if deferred {
                range.bar1_offset
            } else {
                start.checked_add(range.bar1_offset).ok_or(NOT_SUPPORTED)?
            };
            self.extents
                .push_within_capacity(Extent {
                    physical,
                    size: range.size,
                })
                .map_err(|_| NO_MEMORY)?;
        }
        self.device = node.pdev;
        self.gpu = pin.gpu;
        self.owner = owner;
        Ok(())
    }

    fn encode(&self, client: u32, objects: u32, size: u64, allow_mmap: bool) -> Batch {
        Batch {
            device: self.device,
            owner: self.owner,
            client,
            gpu: self.gpu,
            total_objects: objects,
            total_size: size,
            allow_mmap,
            extents: self.extents.as_ptr(),
            extent_count: self.extents.len(),
            pins: self.pins.as_ptr(),
            pin_count: self.pins.len(),
        }
    }

    fn create(&mut self, batch: &Batch) -> Result<*mut b::dma_buf, u32> {
        let buffer = unsafe { nv_rs_vram_export_create(batch) };
        if is_err(buffer) {
            return Err(status(buffer as isize as i32));
        }
        self.transferred = true;
        Ok(buffer)
    }

    fn append(&mut self, fd: i32, index: u32, batch: &Batch) -> Result<(), u32> {
        let rc = unsafe { nv_rs_vram_export_append(fd, index, batch) };
        if rc < 0 {
            return Err(status(rc));
        }
        self.transferred = true;
        Ok(())
    }
}

impl Drop for ResolvedBatch<'_> {
    fn drop(&mut self) {
        if !self.transferred {
            for pin in self.pins.iter() {
                unsafe { nv_rs_rmapi_dmabuf_unpin(self.lock.state().cast(), pin) };
            }
        }
    }
}

// Resolve and pin under NodeLock. If the device was asleep, discard
// those pins before the blocking wake, then authorize the whole batch again.
#[derive(Default)]
struct WakeRetry {
    #[cfg(nv_rs_unified)]
    pending: Option<crate::pci_adapter_native::rtd3::Binding>,
    #[cfg(nv_rs_unified)]
    held: Option<crate::pci_adapter_native::rtd3::Hold>,
}

impl WakeRetry {
    fn check(&mut self, _device: *mut b::pci_dev) -> Result<(), u32> {
        #[cfg(nv_rs_unified)]
        {
            use crate::pci_adapter_native::rtd3;
            let binding = rtd3::binding(_device).map_err(status)?;
            if self.held.is_some() {
                if binding != self.pending { return Err(INVALID_STATE); }
            } else if let Some(id) = binding {
                match rtd3::active(_device) {
                    Ok(hold) => self.held = hold,
                    Err(e) if e == -(b::EAGAIN as i32) => {
                        self.pending = Some(id);
                        return Err(INVALID_STATE);
                    }
                    Err(e) => return Err(status(e)),
                }
            }
        }
        Ok(())
    }

    fn retry(&mut self) -> bool {
        #[cfg(nv_rs_unified)]
        if self.held.is_none() {
            if let Some(id) = self.pending {
                self.held = id.wake().ok();
                return self.held.is_some();
            }
        }
        false
    }
}

pub(super) fn export(
    file: *mut b::file,
    top: &Buffer<'_>,
    pending: &mut Pending,
) -> Result<i32, i32> {
    if top.len != EXPORT_BYTES {
        return Err(EINVAL);
    }
    let context = unsafe { (*file).private_data.cast::<FileContext>() };
    let client = top.word(4);
    let total = top.word(8);
    let count = top.word(12) as usize;
    let index = top.word(16);
    let size = top.qword(24);
    let mut out_fd = -1;
    let code = if client == 0 && total == 0 && count == 0 {
        if !unsafe { b::capable(b::CAP_SYS_ADMIN as i32) } {
            return Err(EPERM);
        }
        let chunk = top.qword(SIZES);
        let size = if chunk == 0 { size } else { chunk };
        if let Some(device) = bar1_device(unsafe { (*context).gpu }).filter(|_| size != 0) {
            #[cfg(nv_rs_unified)]
            let _power = device.binding.map(crate::pci_adapter_native::rtd3::Binding::wake).transpose()?;
            #[cfg(nv_rs_unified)]
            let _guard = NodeLock::lock()?;
            #[cfg(nv_rs_unified)]
            unsafe {
                let node = super::gpu_node(device.minor);
                if !(*node).live || (*node).generation != device.generation
                    || (*node).pdev != device.pci.0
                    || crate::pci_adapter_native::rtd3::binding(device.pci.0)? != device.binding
                {
                    return Err(-(b::ENODEV as i32));
                }
            }
            out_fd = pending
                .reserve(unsafe { nv_rs_dmabuf_export_bar1(device.pci.0, top.qword(OFFSETS), size) });
            if out_fd >= 0 {
                0
            } else {
                status(out_fd)
            }
        } else {
            INVALID_ARGUMENT
        }
    } else if unsafe { top.data.add(32).read() } > 1 {
        NOT_SUPPORTED
    } else if total == 0
        || total as usize > MAX_OBJECTS
        || count == 0
        || count > BATCH_LIMIT
        || index > total
        || count > total.wrapping_sub(index) as usize
        || size == 0
        || size & PAGE_MASK != 0
    {
        INVALID_ARGUMENT
    } else {
        let mut new_buffer = ptr::null_mut();
        let mut wake = WakeRetry::default();
        let result = loop {
            let lock = NodeLock::lock()?;
            let caller = unsafe { Caller::read(context, client, &lock) };
            let mut resolved = ResolvedBatch::new(&lock);
            let attempt = (|| {
                for index in 0..count {
                    resolved.resolve(
                        &caller,
                        Object {
                            handle: top.word(HANDLES.wrapping_add(index.wrapping_mul(4))),
                            offset: top.qword(OFFSETS.wrapping_add(index.wrapping_mul(8))),
                            size: top.qword(SIZES.wrapping_add(index.wrapping_mul(8))),
                        },
                    )?;
                }
                let batch =
                    resolved.encode(client, total, size, unsafe { top.data.add(33).read() } != 0);
                if index == 0 {
                    wake.check(batch.device)?;
                    new_buffer = resolved.create(&batch)?;
                } else {
                    let fd = top.word(0) as i32;
                    resolved.append(fd, index, &batch)?;
                    out_fd = fd;
                }
                Ok(())
            })();
            drop(resolved);
            drop(lock);
            if !wake.retry() { break attempt; }
        };
        if let Err(code) = result {
            code
        } else if !new_buffer.is_null() {
            out_fd = pending.reserve(new_buffer);
            if out_fd >= 0 {
                0
            } else {
                status(out_fd)
            }
        } else {
            0
        }
    };
    if index == 0 || code == 0 {
        top.set_word(0, out_fd.max(-1) as u32);
    }
    top.set_word(STATUS, code);
    Ok(0)
}

struct FileRef(*mut b::file);

impl Drop for FileRef {
    fn drop(&mut self) {
        unsafe { b::fput(self.0) };
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_export_vram_object(
    fd: i32,
    client: u32,
    handle: u32,
    offset: u64,
    size: u64,
    allow_mmap: bool,
    status_out: *mut u32,
    pending: *mut Pending,
) -> i32 {
    unsafe { status_out.write(INVALID_ARGUMENT) };
    if size == 0 || (offset | size) & PAGE_MASK != 0 {
        return EINVAL;
    }
    let file = unsafe { b::fget(fd as u32) };
    if file.is_null() {
        return -(b::EBADF as i32);
    }
    let _file = FileRef(file);
    let ops = unsafe { (*file).f_op };
    if ops != &raw const nv_rs_rmapi_operations && ops != &raw const nv_rs_rmapi_gpu_operations {
        return EINVAL;
    }
    let mut wake = WakeRetry::default();
    let result = loop {
        let Ok(lock) = NodeLock::lock() else {
            return ERESTARTSYS;
        };
        let caller = unsafe { Caller::read((*file).private_data.cast(), client, &lock) };
        let mut exports = ResolvedBatch::new(&lock);
        let attempt = (|| {
            exports.resolve(
                &caller,
                Object {
                    handle,
                    offset,
                    size,
                },
            )?;
            let batch = exports.encode(client, 1, size, allow_mmap);
            wake.check(batch.device)?;
            exports.create(&batch)
        })();
        drop(exports);
        drop(lock);
        if !wake.retry() { break attempt; }
    };
    match result {
        Ok(buffer) => {
            let fd = unsafe { &mut *pending }.reserve(buffer);
            unsafe { status_out.write(if fd >= 0 { 0 } else { status(fd) }) };
            fd
        }
        Err(code) => {
            unsafe { status_out.write(code) };
            EINVAL
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_vram_export_reply(pending: *mut Pending, delivered: bool) {
    if delivered {
        unsafe { (*pending).publish() };
    } else {
        unsafe { ptr::drop_in_place(pending) };
    }
}
