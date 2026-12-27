// SPDX-License-Identifier: MIT
//! Common native Linux structures for the standalone NVDEC and NVENC probes.

use std::{
    ffi::{c_ulong, c_void},
    fmt, ptr,
};

pub type VideoLock = *mut c_void;
pub type Decoder = *mut c_void;
pub type Encoder = *mut c_void;

pub const H264: i32 = 4;
pub const HEVC: i32 = 8;
pub const CHROMA_420: i32 = 1;
pub const NV12: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

#[repr(C)]
#[derive(Default)]
pub struct DecodeCreate {
    pub width: c_ulong,
    pub height: c_ulong,
    pub decode_surfaces: c_ulong,
    pub codec: i32,
    pub chroma: i32,
    pub creation_flags: c_ulong,
    pub bit_depth_minus_8: c_ulong,
    pub intra_decode_only: c_ulong,
    pub max_width: c_ulong,
    pub max_height: c_ulong,
    pub reserved1: c_ulong,
    pub display: Rect,
    pub output_format: i32,
    pub deinterlace_mode: i32,
    pub target_width: c_ulong,
    pub target_height: c_ulong,
    pub output_surfaces: c_ulong,
    pub lock: VideoLock,
    pub target: Rect,
    pub enable_histogram: c_ulong,
    pub reserved2: [c_ulong; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub struct Guid {
    first: u32,
    second: u16,
    third: u16,
    tail: [u8; 8],
}

impl Guid {
    pub const fn new(first: u32, second: u16, third: u16, tail: [u8; 8]) -> Self {
        Self {
            first,
            second,
            third,
            tail,
        }
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-",
            self.first, self.second, self.third
        )?;
        for (index, byte) in self.tail.iter().enumerate() {
            if index == 2 {
                f.write_str("-")?;
            }
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

pub const H264_GUID: Guid = Guid::new(
    0x6bc82762,
    0x4e63,
    0x4ca4,
    [0xaa, 0x85, 0x1e, 0x50, 0xf3, 0x21, 0xf6, 0xbf],
);
pub const HEVC_GUID: Guid = Guid::new(
    0x790cdc88,
    0x4522,
    0x4d7b,
    [0x94, 0x25, 0xbd, 0xa9, 0x97, 0x5f, 0x76, 0x03],
);

pub const fn structure_version(api: u32, revision: u32) -> u32 {
    api | (revision << 16) | (7 << 28)
}

#[repr(C)]
pub struct OpenEncoder {
    version: u32,
    device_type: u32,
    device: *mut c_void,
    reserved: *mut c_void,
    api_version: u32,
    reserved1: [u32; 253],
    reserved2: [*mut c_void; 64],
}

impl OpenEncoder {
    pub fn cuda(api_version: u32, context: *mut c_void) -> Self {
        Self {
            version: structure_version(api_version, 1),
            device_type: 1,
            device: context,
            reserved: ptr::null_mut(),
            api_version,
            reserved1: [0; 253],
            reserved2: [ptr::null_mut(); 64],
        }
    }
}

#[repr(C)]
pub struct EncodeFunctions {
    version: u32,
    reserved: u32,
    pub slots: [*mut c_void; 318],
}

impl EncodeFunctions {
    pub fn new(api: u32) -> Self {
        Self {
            version: structure_version(api, 2),
            reserved: 0,
            slots: [ptr::null_mut(); 318],
        }
    }
}

const _: () = {
    assert!(size_of::<Rect>() == 8);
    assert!(size_of::<DecodeCreate>() == 176);
    assert!(std::mem::offset_of!(DecodeCreate, lock) == 120);
    assert!(size_of::<Guid>() == 16);
    assert!(size_of::<OpenEncoder>() == 1552);
    assert!(size_of::<EncodeFunctions>() == 2552);
};

/// Probe-local entry points never escape the lifetime of their library.
pub struct VideoLibrary(Option<crate::cuda_uvm_probe::Library>);

impl VideoLibrary {
    pub fn open_path(path: &std::ffi::CStr, global: bool) -> Result<Self, String> {
        crate::cuda_uvm_probe::Library::open_path(path, global).map(|lib| Self(Some(lib)))
    }
}

impl std::ops::Deref for VideoLibrary {
    type Target = crate::cuda_uvm_probe::Library;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("video library is open until drop")
    }
}

impl Drop for VideoLibrary {
    fn drop(&mut self) {
        if let Some(lib) = self.0.take() {
            // SAFETY: all calls and callbacks have completed before leaving probe scope.
            unsafe { lib.close() };
        }
    }
}
