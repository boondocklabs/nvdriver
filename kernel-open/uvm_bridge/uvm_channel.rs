// SPDX-License-Identifier: MIT
//! Contiguous USERD and GPFIFO backing for stock UVM channels.

use super::{
    abi::{self, *},
    handle, pointer,
    uvm_memory::{page_align, PAGE_SIZE},
};
use core::{cell::UnsafeCell, ffi::c_void, ptr::NonNull};

use super::uvm_gpu;
#[cfg(not(nv_rs_uvm_resources_standalone))]
use super::uvm_memory::direct_phys;
#[cfg(nv_rs_uvm_resources_standalone)]
use super::uvm_platform;
#[cfg(not(nv_rs_uvm_resources_standalone))]
use core::pin::Pin;
#[cfg(not(nv_rs_uvm_resources_standalone))]
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b,
};

const NO_MEMORY: NV_STATUS = 0x51;
const CHANNEL_ACTIVE: u8 = 1;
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
    fn nv_rs_uvm_iface_filter_live_channels(handles: *const u64, count: usize, live_out: *mut u8) -> u32;
    fn nv_rs_uvm_iface_retain_channel_pages(channel: u64, userd: usize, userd_bytes: usize, gpfifo: usize, gpfifo_bytes: usize) -> u32;
    fn nv_rs_uvm_iface_release_session_completions();

}

struct Pages {
    cpu: NonNull<c_void>,
    bytes: usize,
}

// The channel owns each allocation. Its client accesses the backing through the stock ABI.
unsafe impl Send for Pages {}

impl Pages {
    fn allocate(bytes: usize) -> Option<Self> {
        #[cfg(nv_rs_uvm_resources_standalone)]
        let cpu = uvm_platform::allocate_exact(bytes)?;
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        let cpu = NonNull::new(unsafe {
            b::alloc_pages_exact_noprof(bytes, b::GFP_KERNEL | b::__GFP_ZERO)
        })?;
        Some(Self { cpu, bytes })
    }

    fn physical(&self) -> u64 {
        #[cfg(nv_rs_uvm_resources_standalone)]
        return uvm_platform::direct_phys(self.cpu.as_ptr().addr());
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        direct_phys(self.cpu.as_ptr())
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        #[cfg(nv_rs_uvm_resources_standalone)]
        unsafe {
            uvm_platform::free_exact(self.cpu, self.bytes)
        };
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        unsafe {
            b::free_pages_exact(self.cpu.as_ptr(), self.bytes)
        };
    }
}

struct Backing {
    userd: Pages,
    gpfifo: Pages,
    notifier: UnsafeCell<NvNotification>,
    work_submit: UnsafeCell<u32>,
}

impl Backing {
    fn allocate(fifo_bytes: usize) -> Option<Self> {
        Some(Self {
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
        })
    }
}

struct Channel {
    id: u64,
    #[cfg(nv_rs_uvm_resources_standalone)]
    backing: Backing,
    #[cfg(not(nv_rs_uvm_resources_standalone))]
    backing: KBox<Backing>,
}

#[cfg(nv_rs_uvm_resources_standalone)]
static CHANNELS: uvm_platform::GlobalMutex<[Option<Channel>; MAX_CHANNELS]> =
    uvm_platform::GlobalMutex::new([const { None }; MAX_CHANNELS]);

#[cfg(not(nv_rs_uvm_resources_standalone))]
kernel::sync::global_lock! {
    unsafe(uninit) static CHANNELS: Mutex<[Option<Channel>; MAX_CHANNELS]> =
        [const { None }; MAX_CHANNELS];
}

pub(super) fn init() {
    #[cfg(nv_rs_uvm_resources_standalone)]
    unsafe {
        CHANNELS.init(c"nv_rs_uvm_channels")
    };
    #[cfg(not(nv_rs_uvm_resources_standalone))]
    unsafe {
        CHANNELS.init()
    };
}

impl Channel {
    fn handoff(self) {
        #[cfg(nv_rs_uvm_resources_standalone)]
        let backing = self.backing;
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        let backing = KBox::into_inner(self.backing);
        let userd = core::mem::ManuallyDrop::new(backing.userd);
        let gpfifo = core::mem::ManuallyDrop::new(backing.gpfifo);
        unsafe {
            nv_rs_uvm_iface_retain_channel_pages(
                self.id, userd.cpu.as_ptr().addr(), userd.bytes, gpfifo.cpu.as_ptr().addr(), gpfifo.bytes,
            );
        }
    }
}

pub(super) fn handoff_retiring() {
    let mut channels = CHANNELS.lock();
    for slots in channels.chunks_mut(16) {
        let mut ids = [0; 16];
        let mut live = [0u8; 16];
        for (slot, id) in slots.iter().zip(&mut ids) {
            if let Some(channel) = slot {
                *id = channel.id;
            }
        }
        if ids.iter().all(|&id| id == 0) {
            continue;
        }
        if unsafe { nv_rs_uvm_iface_filter_live_channels(ids.as_ptr(), slots.len(), live.as_mut_ptr()) } != NV_OK {
            continue;
        }
        for (slot, live) in slots.iter_mut().zip(live) {
            if live != CHANNEL_ACTIVE {
                if let Some(channel) = slot.take() {
                    channel.handoff();
                }
            }
        }
    }
}

pub(super) fn drain() {
    handoff_retiring();
    for slot in CHANNELS.lock().iter_mut() {
        if let Some(channel) = slot.take() {
            if unsafe { nv_rs_uvm_iface_channel_destroy(channel.id) } != NV_OK {
                channel.handoff();
            }
        }
    }
    unsafe { nv_rs_uvm_iface_release_session_completions() };
}

uvm_abi! {
    fn nvUvmInterfaceChannelAllocate(tsg: uvmGpuTsgHandle, params: *const UvmGpuChannelAllocParams, channel: *mut uvmGpuChannelHandle, info: *mut UvmGpuChannelInfo) -> NV_STATUS {
        if params.is_null() || channel.is_null() || info.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let entries = unsafe { (*params).numGpFifoEntries };
        let Some(fifo_bytes) = (entries.max(1) as usize).checked_mul(size_of::<UvmGpuPointer>()).and_then(page_align) else {
            return NV_ERR_INVALID_ARGUMENT;
        };
        let Some(backing) = Backing::allocate(fifo_bytes) else { return NO_MEMORY; };
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        let Ok(backing) = KBox::new(backing, GFP_KERNEL) else { return NO_MEMORY; };
        let userd = backing.userd.cpu.as_ptr();
        let gpfifo = backing.gpfifo.cpu.as_ptr();
        let mut id = 0;
        let mut bar0 = 0;
        let mut runlist = 1;
        let mut hardware_channel = 0;
        let tsg = handle(tsg);
        let mut channels = CHANNELS.lock();
        let Some(slot) = channels.iter_mut().find(|slot| slot.is_none()) else {
            return NO_MEMORY;
        };
        let status = unsafe {
            nv_rs_uvm_iface_channel_allocate(tsg, params.cast(), backing.userd.physical(), backing.gpfifo.physical(),
                fifo_bytes as u64, &mut id, &mut runlist, &mut hardware_channel, &mut bar0)
        };
        if status != NV_OK { return status; }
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
        trace_abi!("ChannelAllocate(tsg=0x%llx, ch=0x%llx, rl=%u, chid=%u) -> st=0x%x", tsg, id, runlist, hardware_channel, status);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceChannelDestroy(channel: uvmGpuChannelHandle) {
        let id = handle(channel);
        trace_abi!("ChannelDestroy(ch=0x%llx)", id);
        let mut channels = CHANNELS.lock();
        let status = unsafe { nv_rs_uvm_iface_channel_destroy(id) };
        let backing = channels.iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|entry| entry.id == id))
            .and_then(Option::take);
        if status != NV_OK {
            if let Some(channel) = backing {
                channel.handoff();
            }
        }
    }
}
