// SPDX-License-Identifier: MIT
//! In-process provider for the full codec report. No device or driver is opened.
use super::*;
use std::{
    ffi::{c_void, CStr},
    ptr::NonNull,
};

fn scenario(name: &str) -> bool {
    env::var("CAPS_TEST").as_deref() == Ok(name)
}

impl Rm {
    pub(super) fn ioctl<T>(&self, nr: u32, params: &mut T) -> Result<(), u32> {
        let raw = ptr::from_mut(params);
        // SAFETY: the probe supplies the matching, initialized request type for each opcode.
        unsafe {
            match nr {
                0x2b => {
                    let req = &mut *raw.cast::<RmAlloc>();
                    req.object = req.object.max(1);
                }
                0x2a => {
                    let req = &*raw.cast::<RmControl>();
                    ptr::with_exposed_provenance_mut::<u8>(req.params as usize)
                        .write_bytes(0, req.size as usize);
                }
                0x29 => {
                    let req = &mut *raw.cast::<RmFree>();
                    eprintln!("rm_free");
                    if scenario("rm-free-error") && req.object == 0x20001 {
                        req.status = 0x57;
                    }
                }
                _ => unreachable!(),
            }
        }
        Ok(())
    }
}

pub(super) struct Library;
impl Library {
    pub(super) fn open_path(_: &CStr, _: bool) -> Result<Self, String> {
        Ok(Self)
    }

    pub(super) fn symbol(&self, symbol: &CStr) -> Result<NonNull<c_void>, String> {
        let entry = match symbol.to_bytes() {
            b"cuInit" => init as *mut c_void,
            b"cuDeviceGet" => device as _,
            b"cuDeviceGetName" => name as _,
            b"cuCtxCreate_v2" => context as _,
            b"cuCtxDestroy_v2" => release_context as _,
            b"cuvidGetDecoderCaps" => decoder_caps as _,
            b"cuvidCtxLockCreate" => lock as _,
            b"cuvidCreateDecoder" => decoder as _,
            b"cuvidDestroyDecoder" => release as _,
            b"cuvidCtxLockDestroy" => release_lock as _,
            b"NvEncodeAPIGetMaxSupportedVersion" => version as _,
            b"NvEncodeAPICreateInstance" => instance as _,
            _ => return Err(format!("unexpected symbol {symbol:?}")),
        };
        Ok(NonNull::new(entry).unwrap())
    }
}

// All callbacks use the ABI of the dynamically loaded function table in the probe.
extern "C" fn init(flags: u32) -> Status {
    flags as Status
}
extern "C" fn device(out: &mut Device, ordinal: i32) -> Status {
    *out = ordinal;
    0
}
extern "C" fn name(_: *mut c_char, _: i32, _: Device) -> Status {
    if scenario("name-error") {
        101
    } else {
        0
    }
}
extern "C" fn context(out: &mut Context, _: u32, _: Device) -> Status {
    *out = ptr::dangling_mut();
    0
}
extern "C" fn release(handle: Context) -> Status {
    i32::from(handle.is_null())
}
extern "C" fn release_context(handle: Context) -> Status {
    if scenario("ctx-destroy-error") {
        700
    } else {
        release(handle)
    }
}
extern "C" fn release_lock(handle: VideoLock) -> Status {
    if scenario("lock-destroy-error") {
        700
    } else {
        release(handle)
    }
}
extern "C" fn lock(out: &mut VideoLock, context: Context) -> Status {
    *out = context;
    0
}
extern "C" fn decoder(out: &mut Decoder, create: &mut DecodeCreate) -> Status {
    *out = create.lock;
    0
}
extern "C" fn decoder_caps(out: &mut DecodeCaps) -> Status {
    out.supported = 1;
    0
}
extern "C" fn version(out: &mut u32) -> u32 {
    *out = (12 << 4) | 2;
    0
}
extern "C" fn session(_: &mut OpenEncoder, out: &mut Encoder) -> u32 {
    *out = ptr::dangling_mut();
    0
}
extern "C" fn count(_: Encoder, size: &mut u32) -> u32 {
    *size = if scenario("empty") {
        0
    } else if scenario("oversize") {
        17
    } else {
        2
    };
    if scenario("count-error") {
        8
    } else {
        0
    }
}
extern "C" fn enumerate(_: Encoder, out: *mut Guid, size: u32, n: &mut u32) -> u32 {
    assert_eq!(size, 2);
    // SAFETY: the probe supplies two writable 16-byte GUIDs. Change just the final
    // byte for an absent codec to reject comparisons of only the prefix.
    unsafe {
        out.write(HEVC_GUID);
        out.add(1).write(H264_GUID);
        if scenario("h264-only") || scenario("neither") {
            *out.cast::<u8>().add(15) ^= 1;
        }
        if scenario("hevc-only") || scenario("neither") {
            *out.cast::<u8>().add(31) ^= 1;
        }
    }
    *n = if scenario("short") {
        1
    } else if scenario("overrun") {
        size + 1
    } else {
        size
    };
    if scenario("list-error") {
        8
    } else {
        0
    }
}
extern "C" fn caps(_: Encoder, codec: Guid, p: &mut EncodeCaps, out: &mut i32) -> u32 {
    let h264 = codec == H264_GUID;
    eprintln!("{}:{}", if h264 { "h264" } else { "hevc" }, p.query);
    if h264 && scenario("h264-error") && p.query == 16 {
        return 8;
    }
    if !h264 && scenario("hevc-error") && p.query == 46 {
        return 20;
    }
    *out = 0;
    0
}
extern "C" fn destroy(encoder: Encoder) -> u32 {
    eprintln!("destroy");
    u32::from(encoder.is_null())
}
extern "C" fn instance(list: &mut EncodeFunctions) -> u32 {
    list.slots[29] = session as _;
    list.slots[1] = count as _;
    list.slots[4] = enumerate as _;
    list.slots[7] = caps as _;
    list.slots[27] = destroy as _;
    0
}
