// SPDX-License-Identifier: MIT
#![allow(dead_code, non_camel_case_types, unused_unsafe)]
use std::{
    ptr,
    sync::atomic::{AtomicU32, Ordering::SeqCst},
};

// CACHE
static UNPINS: AtomicU32 = AtomicU32::new(0);
struct KmsPages {
    pages: *mut *mut u8,
    count: u32,
    cache: PageCache,
    token: u64,
}
struct Pages;
// BACKING
fn nv_rs_modeset_unpin_system_pages(pin: &KmsPages) {
    assert_eq!(pin.token, 7);
    UNPINS.fetch_add(1, SeqCst);
}
mod bindings {
    pub const ENODEV: u32 = 19;
    pub const ENOMEM: u32 = 12;
    pub const EBUSY: u32 = 16;
}
struct Display {
    h_client: u32,
    rm_disp_ready: bool,
    caps: Caps,
}
struct Caps {
    window_channel_class: u32,
}
#[derive(Default)]
struct Vram {
    size: u64,
    kind: u8,
    offset: u64,
    bar1: u64,
}
struct Memory {
    size: u64,
    is_vidmem: u8,
    rm_mem_handle: u32,
    vram_offset: u64,
    vram_resolved: bool,
    bar1_phys: u64,
    pages: *mut *mut u8,
    cpu_cache: PageCache,
    page_count: u32,
}
struct Entry {
    memory: Memory,
    _pages: Option<Backing>,
}
impl Memory {
    fn new(_: u64, size: u64, _: u8, _: u8) -> Option<Self> {
        Some(Self {
            size,
            is_vidmem: 0,
            rm_mem_handle: 0,
            vram_offset: 0,
            vram_resolved: false,
            bar1_phys: 0,
            pages: ptr::null_mut(),
            cpu_cache: PageCache::Cached,
            page_count: 0,
        })
    }
}
impl Entry {
    fn allocate(memory: Memory, _: Option<Pages>) -> Option<Box<Self>> {
        Some(Box::new(Self {
            memory,
            _pages: None,
        }))
    }
    fn destroy(self: Box<Self>, _: &Display) {}
}
mod kms {
    use super::*;
    type KBox<T> = Box<T>;
    const PAGE: u64 = 4096;
    const MEMORY_BASE: u32 = 1;
    const DEVICE: u32 = 2;
    mod kernel {
        pub mod fs {
            pub struct LocalFile(pub u32);
            impl LocalFile {
                pub fn fget(fd: u32) -> Result<Self, ()> {
                    if fd == u32::MAX { Err(()) } else { Ok(Self(fd)) }
                }
            }
        }
    }
    fn align_size(n: u64) -> Option<u64> {
        Some(n)
    }
    fn next_handle(_: &Display) -> Option<u64> {
        Some(1)
    }
    fn nv_rs_modeset_import_rm_file(
        _: u32, file: &kernel::fs::LocalFile, parent: u32, handle: u32,
    ) -> Result<u32, i32> {
        assert_eq!(parent, DEVICE);
        if file.0 != 1 { return Err(EINVAL); }
        Ok(handle)
    }
    fn kms_rm_free(_: u32, _: u32, _: u32) {}
    fn nv_rs_modeset_query_rm_mem(_: u32, _: u32, _: &mut Vram) -> i32 {
        -19
    }
    fn attach_ctxdma(_: &Display, _: &mut Memory) -> bool {
        unreachable!()
    }
    fn nv_rs_modeset_pin_system_pages(client: u32, _: u32) -> Result<KmsPages, i32> {
        if client > 2 {
            return Err(-(client as i32));
        }
        Ok(KmsPages {
            pages: ptr::dangling_mut(),
            count: 16,
            cache: PageCache::for_allocation(2, client == 2),
            token: 7,
        })
    }
    // IMPORT
}
mod b {
    #[repr(C)]
    pub struct drm_gem_object {
        pub dev: usize,
    }
}
#[repr(C)]
struct Gem {
    obj: b::drm_gem_object,
    host_pages: bool,
    kind: u32,
    memory: *mut Memory,
    user_pages: *mut u8,
}
struct DeviceAccess;
impl DeviceAccess {
    fn enter(_: usize) -> Result<Self, i32> {
        Ok(Self)
    }
}
const NVKMS: u32 = 0;
const USERMEMORY: u32 = 2;
const ENODEV: i32 = -19;
const EINVAL: i32 = -22;
const EOPNOTSUPP: i32 = -95;
// PIN
fn main() {
    for (client, size, expected) in [
        (2, 65536, Some(2)),
        (1, 4096, Some(1)),
        (2, 69632, None),
        (12, 4096, None),
        (16, 4096, None),
        (95, 4096, Some(0)),
    ] {
        let display = Display {
            h_client: client,
            rm_disp_ready: false,
            caps: Caps {
                window_channel_class: 0,
            },
        };
        let before = UNPINS.load(SeqCst);
        for bad_fd in [0, u32::MAX] {
            assert!(kms::import_fd(&display, bad_fd, size, 1, |_| unreachable!()).is_null());
        }
        let mut held = None;
        let memory = kms::import_fd(&display, 1, size, 1, |entry| {
            let entry = held.insert(entry);
            &raw mut entry.memory
        });
        assert_eq!(!memory.is_null(), expected.is_some());
        if let Some(mode) = expected {
            let mut gem = Gem {
                obj: b::drm_gem_object { dev: 1 },
                host_pages: mode != 0,
                kind: NVKMS,
                memory,
                user_pages: ptr::null_mut(),
            };
            assert_eq!(
                unsafe { gem_pin(&raw mut gem.obj) },
                if mode == 0 { -95 } else { 0 }
            );
            let mem = &held.as_ref().unwrap().memory;
            assert_eq!(mem.cpu_cache as u32, mode);
            assert_eq!(mem.is_vidmem, 0);
            if mode != 0 {
                assert_eq!((mem.page_count, mem.size), (16, 65536));
            }
            assert_eq!(UNPINS.load(SeqCst), before);
        }
        drop(held);
        assert_eq!(UNPINS.load(SeqCst), before + u32::from(client <= 2));
    }
}
