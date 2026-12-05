// SPDX-License-Identifier: MIT
//! Contiguous USERD and GPFIFO backing for stock UVM channels.

use super::{
    abi::{self, *},
    handle, pointer, uvm_gpu,
    uvm_memory::{PAGE_SIZE, direct_phys, page_align},
};
use core::{cell::UnsafeCell, ffi::c_void, pin::Pin, ptr::NonNull};
use kernel::{
    alloc::{KBox, flags::GFP_KERNEL},
    bindings as b,
};

const NO_MEMORY: NV_STATUS = 0x51;
const MAX_CHANNELS: usize = 256;
const VOLTA_CHANNEL_GPFIFO_A: NvU32 = 0xc36f;

unsafe extern "C" {
    fn nv_rs_uvm_iface_channel_allocate(
        tsg: u64,
        params: *const c_void,
        userd: u64,
        gpfifo: u64,
        gpfifo_size: u64,
        channel: *mut u64,
        runlist: *mut u32,
        hardware_channel: *mut u32,
        bar0: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_channel_destroy(channel: u64) -> u32;
}

struct Pages {
    cpu: NonNull<c_void>,
    bytes: usize,
}

// The channel owns each allocation. Its client accesses the backing through the stock ABI.
unsafe impl Send for Pages {}

impl Pages {
    fn allocate(bytes: usize) -> Option<Self> {
        let cpu = NonNull::new(unsafe {
            b::alloc_pages_exact_noprof(bytes, b::GFP_KERNEL | b::__GFP_ZERO)
        })?;
        Some(Self { cpu, bytes })
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        unsafe { b::free_pages_exact(self.cpu.as_ptr(), self.bytes) };
    }
}

struct Backing {
    userd: Pages,
    gpfifo: Pages,
    notifier: UnsafeCell<NvNotification>,
    work_submit: UnsafeCell<u32>,
}

impl Backing {
    fn allocate(fifo_bytes: usize) -> Option<KBox<Self>> {
        KBox::new(
            Self {
                userd: Pages::allocate(PAGE_SIZE)?,
                gpfifo: Pages::allocate(fifo_bytes)?,
                notifier: UnsafeCell::new(NvNotification {
                    timeStamp: NvNotificationRec__bindgen_ty_1 {
                        nanoseconds: [0; 2],
                    },
                    info32: 0,
                    info16: 0,
                    status: 0,
                }),
                work_submit: UnsafeCell::new(0),
            },
            GFP_KERNEL,
        )
        .ok()
    }
}

struct Channel {
    id: u64,
    backing: KBox<Backing>,
}

kernel::sync::global_lock! {
    unsafe(uninit) static CHANNELS: Mutex<[Option<Channel>; MAX_CHANNELS]> =
        [const { None }; MAX_CHANNELS];
}

pub(super) fn init() {
    unsafe { CHANNELS.init() };
}

pub(super) fn drain() {
    for slot in CHANNELS.lock().iter_mut() {
        *slot = None;
    }
}

uvm_abi! {
    fn nvUvmInterfaceChannelAllocate(tsg: uvmGpuTsgHandle, params: *const UvmGpuChannelAllocParams, channel: *mut uvmGpuChannelHandle, info: *mut UvmGpuChannelInfo) -> NV_STATUS {
        if params.is_null() || channel.is_null() || info.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let entries = unsafe { (*params).numGpFifoEntries };
        let Some(fifo_bytes) = (entries.max(1) as usize).checked_mul(size_of::<UvmGpuPointer>()).and_then(page_align) else {
            return NV_ERR_INVALID_ARGUMENT;
        };
        let Some(backing) = Backing::allocate(fifo_bytes) else { return NO_MEMORY; };
        let userd = backing.userd.cpu.as_ptr();
        let gpfifo = backing.gpfifo.cpu.as_ptr();
        let mut id = 0;
        let mut bar0 = 0;
        let mut runlist = 1;
        let mut hardware_channel = 0;
        let tsg = handle(tsg);
        let status = unsafe {
            nv_rs_uvm_iface_channel_allocate(tsg, params.cast(), direct_phys(userd), direct_phys(gpfifo),
                fifo_bytes as u64, &mut id, &mut runlist, &mut hardware_channel, &mut bar0)
        };
        if status != NV_OK { return status; }
        let mut channels = CHANNELS.lock();
        let Some(slot) = channels.iter_mut().find(|slot| slot.is_none()) else {
            drop(channels);
            unsafe { nv_rs_uvm_iface_channel_destroy(id) };
            return NO_MEMORY;
        };
        let channel_backing = slot.insert(Channel { id, backing });
        unsafe {
            channel.write(pointer(id));
            info.write_bytes(0, 1);
            (*info).gpGet = userd.cast::<u8>().add(0x88).cast();
            (*info).gpPut = userd.cast::<u8>().add(0x8c).cast();
            (*info).gpFifoEntries = gpfifo.cast();
            (*info).numGpFifoEntries = entries;
            (*info).channelClassNum = VOLTA_CHANNEL_GPFIFO_A;
            (*info).errorNotifier = channel_backing.backing.notifier.get();
            (*info).hwRunlistId = runlist;
            (*info).hwChannelId = hardware_channel;
            (*info).workSubmissionOffset = if bar0 == 0 {
                channel_backing.backing.work_submit.get()
            } else {
                pointer(bar0 + 0x810090)
            };
            (*info).workSubmissionToken = hardware_channel;
        }
        drop(channels);
        uvm_gpu::set_tsg_bar0(tsg, bar0);
        trace!("ChannelAllocate(tsg={:#x}, ch={:#x}, rl={}, chid={}) -> st={:#x}", tsg, id, runlist, hardware_channel, status);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceChannelDestroy(channel: uvmGpuChannelHandle) {
        let id = handle(channel);
        trace!("ChannelDestroy(ch={:#x})", id);
        unsafe { nv_rs_uvm_iface_channel_destroy(id) };
        let backing = CHANNELS.lock().iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|entry| entry.id == id))
            .and_then(Option::take);
        drop(backing);
    }
}
