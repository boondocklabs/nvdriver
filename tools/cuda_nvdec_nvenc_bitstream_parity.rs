// SPDX-License-Identifier: MIT
//! Encode synthetic NV12 with NVENC and decode the resulting bitstream with NVDEC.
//! Build: rustc --edition=2024 -O tools/cuda_nvdec_nvenc_bitstream_parity.rs -o target/hardware-hello/cuda-nvdec-nvenc-bitstream-parity

mod cuda_bitstream_abi;
#[allow(unused_imports)]
mod cuda_stress_probe;
mod cuda_uvm_probe;
#[allow(dead_code)]
mod cuda_video_abi;

use cuda_bitstream_abi::*;
use cuda_stress_probe::{hash_bytes, HASH_OFFSET};
use cuda_uvm_probe::{entry_points, Context, Device, DevicePtr, Library, Status};
use cuda_video_abi::{
    structure_version, DecodeCreate, Decoder, EncodeFunctions, Encoder, Guid, OpenEncoder, Rect,
    VideoLibrary, VideoLock, H264, H264_GUID, HEVC, HEVC_GUID, NV12,
};
use std::{
    env,
    ffi::{c_char, c_ulong, c_void},
    process::ExitCode,
    ptr, slice,
};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 256;
const FRAMES: u32 = 4;
const API_VERSION: u32 = 11 | (1 << 24);
const ABI_EXTENDED: u32 = 1 << 31;
const PRESET_P4: Guid = Guid::new(
    0x90a7b826,
    0xdf06,
    0x4862,
    [0xb9, 0xd2, 0xcd, 0x6d, 0x73, 0xa0, 0x86, 0x81],
);
const PRESET_DEFAULT: Guid = Guid::new(
    0xb2dfd148,
    0x2b6e,
    0x439a,
    [0x8b, 0x99, 0xb3, 0x10, 0xa3, 0xb9, 0x07, 0x54],
);

const fn version(revision: u32) -> u32 {
    structure_version(API_VERSION, revision)
}

type Download = unsafe extern "C" fn(*mut c_void, DevicePtr, usize) -> Status;
type CreateInstance = unsafe extern "C" fn(*mut EncodeFunctions) -> u32;

entry_points! {
    Cuda {
        init: fn(u32) = c"cuInit";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        name: fn(*mut c_char, i32, Device) = c"cuDeviceGetName";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
    }
}

macro_rules! encoder_api {
    ($($name:ident: fn($($parameter:ty),*) = $index:literal;)+) => {
        struct EncodeApi {
            $($name: unsafe extern "C" fn($($parameter),*) -> u32,)+
        }
        impl EncodeApi {
            fn load(table: &EncodeFunctions) -> Option<Self> {
                if [$(table.slots[$index],)+].iter().any(|slot| slot.is_null()) {
                    return None;
                }
                // Each slot has the corresponding declared Video Codec SDK ABI.
                Some(Self { $($name: unsafe { std::mem::transmute(table.slots[$index]) },)+ })
            }
        }
    };
}

encoder_api! {
    open: fn(*mut OpenEncoder, *mut Encoder) = 29;
    init: fn(Encoder, *mut EncodeInit) = 11;
    create_in: fn(Encoder, *mut InputBuffer) = 12;
    destroy_in: fn(Encoder, *mut c_void) = 13;
    create_bs: fn(Encoder, *mut BitstreamBuffer) = 14;
    destroy_bs: fn(Encoder, *mut c_void) = 15;
    encode: fn(Encoder, *mut Picture) = 16;
    lock_bs: fn(Encoder, *mut LockedBitstream) = 17;
    unlock_bs: fn(Encoder, *mut c_void) = 18;
    lock_in: fn(Encoder, *mut LockedInput) = 19;
    unlock_in: fn(Encoder, *mut c_void) = 20;
    destroy: fn(Encoder) = 27;
}

struct Encoded {
    open_rc: u32,
    preset_rc: u32,
    init_rc: u32,
    input_rc: u32,
    stream_rc: u32,
    error: u32,
    frames: u32,
    bytes: Vec<u8>,
    hash: u64,
}

impl Default for Encoded {
    fn default() -> Self {
        Self {
            open_rc: 999,
            preset_rc: 999,
            init_rc: 999,
            input_rc: 999,
            stream_rc: 999,
            error: 0,
            frames: 0,
            bytes: Vec::new(),
            hash: HASH_OFFSET,
        }
    }
}

impl Encoded {
    fn passed(&self) -> bool {
        [
            self.open_rc,
            self.preset_rc,
            self.init_rc,
            self.input_rc,
            self.stream_rc,
            self.error,
        ] == [0; 6]
            && self.frames == FRAMES
            && !self.bytes.is_empty()
    }
}

fn fill_nv12(output: &mut [u8], pitch: usize, frame: u32) {
    for (y, row) in output
        .chunks_exact_mut(pitch)
        .take(HEIGHT as usize)
        .enumerate()
    {
        for (x, value) in row[..WIDTH as usize].iter_mut().enumerate() {
            let block = (((x as u32 + frame * 16) >> 4) ^ ((y as u32 + frame * 8) >> 4)) & 1;
            *value = (32 + (x as u32 * 120) / WIDTH + block * 64).min(235) as u8;
        }
    }
    for (y, row) in output
        .chunks_exact_mut(pitch)
        .skip(HEIGHT as usize)
        .enumerate()
    {
        for (pair, uv) in row[..WIDTH as usize].chunks_exact_mut(2).enumerate() {
            uv[0] = (80 + ((2 * pair as u32 + frame * 12) & 0x5f)) as u8;
            uv[1] = (160 - ((y as u32 + frame * 8) & 0x3f)) as u8;
        }
    }
}

fn enc_step(rc: u32) -> Result<(), u32> {
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

fn encode_frames(
    api: &EncodeApi,
    encoder: Encoder,
    input: *mut c_void,
    stream: *mut c_void,
    result: &mut Encoded,
) {
    for frame in 0..FRAMES {
        let operation = (|| {
            let mut locked = LockedInput {
                version: version(1),
                input_buffer: input,
                ..Default::default()
            };
            unsafe { enc_step((api.lock_in)(encoder, &mut locked))? };
            let pitch = locked.pitch as usize;
            let size = pitch.checked_mul((HEIGHT + HEIGHT / 2) as usize);
            if let Some(size) = size.filter(|&size| {
                !locked.buffer_data_ptr.is_null()
                    && pitch >= WIDTH as usize
                    && size <= isize::MAX as usize
            }) {
                // The locked input buffer is writable until nvEncUnlockInputBuffer.
                let bytes =
                    unsafe { slice::from_raw_parts_mut(locked.buffer_data_ptr.cast(), size) };
                fill_nv12(bytes, pitch, frame);
                unsafe { enc_step((api.unlock_in)(encoder, input))? };
            } else {
                unsafe { (api.unlock_in)(encoder, input) };
                return Err(8);
            }
            let mut picture = Picture {
                version: version(4) | ABI_EXTENDED,
                input_width: WIDTH,
                input_height: HEIGHT,
                input_pitch: locked.pitch,
                encode_pic_flags: if frame == 0 { 2 } else { 0 },
                frame_idx: frame,
                input_time_stamp: u64::from(frame),
                input_buffer: input,
                output_bitstream: stream,
                buffer_fmt: 1,
                picture_struct: 1,
                ..Default::default()
            };
            let mut output = LockedBitstream {
                version: version(1),
                output_bitstream: stream,
                ..Default::default()
            };
            unsafe {
                enc_step((api.encode)(encoder, &mut picture))?;
                enc_step((api.lock_bs)(encoder, &mut output))?;
            }

            let size = output.bitstream_size_in_bytes as usize;
            let stored = if size != 0 && !output.bitstream_buffer_ptr.is_null() {
                if result.bytes.try_reserve(size).is_err() {
                    Err(10)
                } else {
                    // The encoder keeps the bitstream mapped until it is unlocked.
                    let bytes = unsafe {
                        slice::from_raw_parts(output.bitstream_buffer_ptr.cast::<u8>(), size)
                    };
                    result.bytes.extend_from_slice(bytes);
                    result.hash = hash_bytes(result.hash, bytes.iter().copied());
                    Ok(())
                }
            } else {
                Ok(())
            };
            unsafe { (api.unlock_bs)(encoder, stream) };
            stored
        })();
        if let Err(rc) = operation {
            result.error = rc;
            break;
        }
        result.frames += 1;
    }
    let mut eos = Picture {
        version: version(4) | ABI_EXTENDED,
        encode_pic_flags: 8,
        ..Default::default()
    };
    unsafe { (api.encode)(encoder, &mut eos) };
}

fn encode_probe(context: Context, codec: Guid) -> Encoded {
    let mut result = Encoded::default();
    let lib = VideoLibrary::open_path(c"libnvidia-encode.so.1", false);
    if result.bytes.try_reserve_exact(256 * 1024).is_err() {
        return result;
    }
    let Ok(lib) = lib else {
        return result;
    };
    let Ok(symbol) = lib.symbol(c"NvEncodeAPICreateInstance") else {
        return result;
    };
    let create: CreateInstance = unsafe { std::mem::transmute(symbol.as_ptr()) };
    let mut table = EncodeFunctions::new(API_VERSION);
    if unsafe { create(&mut table) } != 0 {
        return result;
    }
    let Some(api) = EncodeApi::load(&table) else {
        return result;
    };

    let mut encoder = ptr::null_mut();
    result.open_rc =
        unsafe { (api.open)(&mut OpenEncoder::cuda(API_VERSION, context), &mut encoder) };
    if result.open_rc != 0 || encoder.is_null() {
        return result;
    }

    type PresetEx = unsafe extern "C" fn(Encoder, Guid, Guid, u32, *mut Preset) -> u32;
    type PresetBasic = unsafe extern "C" fn(Encoder, Guid, Guid, *mut Preset) -> u32;
    let mut preset = Preset {
        version: version(4),
        preset_cfg: EncodeConfig {
            version: version(7) | ABI_EXTENDED,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut preset_guid = PRESET_P4;
    unsafe {
        if !table.slots[39].is_null() {
            let preferred: PresetEx = std::mem::transmute(table.slots[39]);
            result.preset_rc = preferred(encoder, codec, preset_guid, 1, &mut preset);
        }
        if result.preset_rc != 0 && !table.slots[10].is_null() {
            let fallback: PresetBasic = std::mem::transmute(table.slots[10]);
            preset_guid = PRESET_DEFAULT;
            result.preset_rc = fallback(encoder, codec, preset_guid, &mut preset);
        }
        if result.preset_rc == 0 {
            let mut config = preset.preset_cfg;
            config.gop_length = FRAMES;
            config.frame_interval_p = 1;
            let mut init = EncodeInit {
                version: version(5) | ABI_EXTENDED,
                encode_guid: codec,
                preset_guid,
                encode_width: WIDTH,
                encode_height: HEIGHT,
                dar_width: WIDTH,
                dar_height: HEIGHT,
                frame_rate_num: 30,
                frame_rate_den: 1,
                enable_ptd: 1,
                encode_config: &mut config,
                max_encode_width: WIDTH,
                max_encode_height: HEIGHT,
                tuning_info: 1,
                ..Default::default()
            };
            result.init_rc = (api.init)(encoder, &mut init);
        }
        if result.init_rc == 0 {
            let mut input = InputBuffer {
                version: version(1),
                width: WIDTH,
                height: HEIGHT,
                buffer_fmt: 1,
                ..Default::default()
            };
            let mut stream = BitstreamBuffer {
                version: version(1),
                ..Default::default()
            };
            result.input_rc = (api.create_in)(encoder, &mut input);
            result.stream_rc = (api.create_bs)(encoder, &mut stream);
            if result.input_rc == 0 && result.stream_rc == 0 {
                encode_frames(
                    &api,
                    encoder,
                    input.input_buffer,
                    stream.bitstream_buffer,
                    &mut result,
                );
            }
            if result.stream_rc == 0 {
                (api.destroy_bs)(encoder, stream.bitstream_buffer);
            }
            if result.input_rc == 0 {
                (api.destroy_in)(encoder, input.input_buffer);
            }
        }
        (api.destroy)(encoder);
    }
    result
}

type Parser = *mut c_void;
entry_points! {
    DecodeApi {
        make_lock: fn(*mut VideoLock, Context) = c"cuvidCtxLockCreate";
        drop_lock: fn(VideoLock) = c"cuvidCtxLockDestroy";
        make_decoder: fn(*mut Decoder, *mut DecodeCreate) = c"cuvidCreateDecoder";
        drop_decoder: fn(Decoder) = c"cuvidDestroyDecoder";
        decode: fn(Decoder, *mut c_void) = c"cuvidDecodePicture";
        map: fn(Decoder, i32, *mut DevicePtr, *mut u32, *mut Processing) = c"cuvidMapVideoFrame64";
        unmap: fn(Decoder, DevicePtr) = c"cuvidUnmapVideoFrame64";
        make_parser: fn(*mut Parser, *mut ParserParams) = c"cuvidCreateVideoParser";
        parse: fn(Parser, *mut Packet) = c"cuvidParseVideoData";
        drop_parser: fn(Parser) = c"cuvidDestroyVideoParser";
    }
}

struct Decoded {
    parser_rc: Status,
    parse_rc: Status,
    eos_rc: Status,
    parser_destroy_rc: Status,
    decoder_destroy_rc: Status,
    lock_destroy_rc: Status,
    error: Status,
    sequences: u32,
    decoded: u32,
    displayed: u32,
    width: u32,
    height: u32,
    bytes: u64,
    hash: u64,
    first_y: [u8; 8],
}

impl Default for Decoded {
    fn default() -> Self {
        Self {
            parser_rc: -1,
            parse_rc: -1,
            eos_rc: -1,
            parser_destroy_rc: -1,
            decoder_destroy_rc: -1,
            lock_destroy_rc: -1,
            error: 0,
            sequences: 0,
            decoded: 0,
            displayed: 0,
            width: 0,
            height: 0,
            bytes: 0,
            hash: HASH_OFFSET,
            first_y: [0; 8],
        }
    }
}

impl Decoded {
    fn passed(&self) -> bool {
        [self.parser_rc, self.parse_rc, self.eos_rc, self.error] == [0; 4]
            && [
                self.parser_destroy_rc,
                self.decoder_destroy_rc,
                self.lock_destroy_rc,
            ] == [0; 3]
            && self.decoded == FRAMES
            && self.displayed == FRAMES
    }
}

struct DecodeState<'api> {
    api: &'api DecodeApi,
    download: Download,
    lock: VideoLock,
    decoder: Decoder,
    result: Decoded,
}

unsafe extern "C" fn sequence(user: *mut c_void, format: *mut VideoFormat) -> i32 {
    let (Some(state), Some(format)) =
        (unsafe { user.cast::<DecodeState<'_>>().as_mut() }, unsafe {
            format.as_ref()
        })
    else {
        return 0;
    };
    state.result.sequences += 1;
    state.result.width = format.coded_width;
    state.result.height = format.coded_height;
    let surfaces = format.min_num_decode_surfaces.max(4);
    if state.decoder.is_null() {
        let width = c_ulong::from(format.coded_width);
        let height = c_ulong::from(format.coded_height);
        let area = Rect {
            right: width as i16,
            bottom: height as i16,
            ..Default::default()
        };
        let mut create = DecodeCreate {
            width,
            height,
            decode_surfaces: c_ulong::from(surfaces),
            codec: format.codec,
            chroma: format.chroma_format,
            bit_depth_minus_8: c_ulong::from(format.bit_depth_luma_minus8),
            max_width: width,
            max_height: height,
            display: area,
            output_format: NV12,
            target_width: width,
            target_height: height,
            output_surfaces: 2,
            lock: state.lock,
            target: area,
            ..Default::default()
        };
        let rc = unsafe { (state.api.make_decoder)(&mut state.decoder, &mut create) };
        if rc != 0 {
            state.result.error = rc;
            return 0;
        }
    }
    i32::from(surfaces)
}

unsafe extern "C" fn decode_picture(user: *mut c_void, picture: *mut c_void) -> i32 {
    let Some(state) = (unsafe { user.cast::<DecodeState<'_>>().as_mut() }) else {
        return 0;
    };
    if state.decoder.is_null() {
        return 0;
    }
    let rc = unsafe { (state.api.decode)(state.decoder, picture) };
    if rc != 0 {
        state.result.error = rc;
        return 0;
    }
    state.result.decoded += 1;
    1
}

impl DecodeState<'_> {
    fn read_frame(&self, address: DevicePtr, pitch: usize) -> Result<Vec<u8>, Status> {
        let (width, height) = (self.result.width as usize, self.result.height as usize);
        if width == 0 || height == 0 || pitch < width {
            return Err(-4);
        }
        let plane_height = height.checked_add(height / 2).ok_or(-4)?;
        let bytes = pitch.checked_mul(plane_height).ok_or(-4)?;
        let mut host = Vec::<u8>::new();
        host.try_reserve_exact(bytes).map_err(|_| -2)?;
        let rc = unsafe { (self.download)(host.as_mut_ptr().cast(), address, bytes) };
        if rc != 0 {
            return Err(rc);
        }
        // A successful CUDA copy initializes every byte in the host buffer.
        unsafe { host.set_len(bytes) };
        Ok(host)
    }
}

unsafe extern "C" fn display(user: *mut c_void, frame: *mut DisplayInfo) -> i32 {
    let (Some(state), Some(frame)) = (unsafe { user.cast::<DecodeState<'_>>().as_mut() }, unsafe {
        frame.as_ref()
    }) else {
        return 1;
    };
    if state.decoder.is_null() {
        return 1;
    }
    let (mut address, mut pitch) = (0, 0);
    let mut params = Processing {
        progressive_frame: frame.progressive_frame,
        top_field_first: frame.top_field_first,
        ..Default::default()
    };
    let rc = unsafe {
        (state.api.map)(
            state.decoder,
            frame.picture_index,
            &mut address,
            &mut pitch,
            &mut params,
        )
    };
    if rc != 0 {
        state.result.error = rc;
        return 0;
    }
    let pixels = state.read_frame(address, pitch as usize);
    let unmap_rc = unsafe { (state.api.unmap)(state.decoder, address) };

    let host = match pixels {
        Ok(_) if unmap_rc != 0 => {
            state.result.error = unmap_rc;
            return 0;
        }
        Ok(host) => host,
        Err(rc) => {
            state.result.error = rc;
            return 0;
        }
    };
    let result = &mut state.result;
    for row in host.chunks_exact(pitch as usize) {
        let active = &row[..result.width as usize];
        result.hash = hash_bytes(result.hash, active.iter().copied());
        result.bytes += u64::from(result.width);
    }
    if result.displayed == 0 && result.width >= 8 {
        result.first_y.copy_from_slice(&host[..8]);
    }
    result.displayed += 1;
    1
}

fn decode_probe(context: Context, download: Download, codec: i32, bytes: &[u8]) -> Decoded {
    let lib = VideoLibrary::open_path(c"libnvcuvid.so.1", false);
    if bytes.is_empty() {
        return Decoded::default();
    }
    let Ok(lib) = lib else {
        return Decoded::default();
    };
    let Ok(api) = DecodeApi::load(&lib) else {
        return Decoded::default();
    };
    let mut state = DecodeState {
        api: &api,
        download,
        lock: ptr::null_mut(),
        decoder: ptr::null_mut(),
        result: Decoded::default(),
    };
    unsafe {
        if (api.make_lock)(&mut state.lock, context) != 0 {
            return state.result;
        }
        let mut parser = ptr::null_mut();
        let mut params = ParserParams {
            codec_type: codec,
            ul_max_num_decode_surfaces: 8,
            annex_b: 1,
            p_user_data: ptr::from_mut(&mut state).cast(),
            pfn_sequence_callback: Some(sequence),
            pfn_decode_picture: Some(decode_picture),
            pfn_display_picture: Some(display),
            ..Default::default()
        };
        state.result.parser_rc = (api.make_parser)(&mut parser, &mut params);
        if state.result.parser_rc == 0 && !parser.is_null() {
            let mut packet = Packet {
                payload_size: bytes.len() as c_ulong,
                payload: bytes.as_ptr(),
                ..Default::default()
            };
            state.result.parse_rc = (api.parse)(parser, &mut packet);
            let mut eos = Packet {
                flags: 1,
                ..Default::default()
            };
            state.result.eos_rc = (api.parse)(parser, &mut eos);
            state.result.parser_destroy_rc = (api.drop_parser)(parser);
        }
        if !state.decoder.is_null() {
            state.result.decoder_destroy_rc = (api.drop_decoder)(state.decoder);
        }
        state.result.lock_destroy_rc = (api.drop_lock)(state.lock);
    }
    state.result
}

fn report(
    codec: &str,
    device: &str,
    enc: &Encoded,
    dec: &Decoded,
    context_destroy_rc: Status,
) -> ExitCode {
    let passed = context_destroy_rc == 0 && enc.passed() && dec.passed();
    let [a, b, c, d, e, f, g, h] = dec.first_y;
    println!(
        concat!(
            r#"{{"passed":{},"codec":"{}","device":"{}","context_destroy_rc":{},"#,
            r#""nvenc":{{"open_rc":{},"preset_rc":{},"init_rc":{},"inbuf_rc":{},"bsbuf_rc":{},"#,
            r#""err_rc":{},"frames":{},"bitstream_bytes":{},"bitstream_hash":"{:016x}"}},"#,
            r#""nvdec":{{"parser_rc":{},"parse_rc":{},"eos_rc":{},"last_err":{},"parser_destroy_rc":{},"decoder_destroy_rc":{},"lock_destroy_rc":{},"#,
            r#""seq_count":{},"dec_count":{},"disp_count":{},"w":{},"h":{},"#,
            r#""yuv_bytes":{},"yuv_hash":"{:016x}","first_y":[{},{},{},{},{},{},{},{}]}}}}"#,
        ),
        passed,
        codec,
        device,
        context_destroy_rc,
        enc.open_rc,
        enc.preset_rc,
        enc.init_rc,
        enc.input_rc,
        enc.stream_rc,
        enc.error,
        enc.frames,
        enc.bytes.len(),
        enc.hash,
        dec.parser_rc,
        dec.parse_rc,
        dec.eos_rc,
        dec.error,
        dec.parser_destroy_rc,
        dec.decoder_destroy_rc,
        dec.lock_destroy_rc,
        dec.sequences,
        dec.decoded,
        dec.displayed,
        dec.width,
        dec.height,
        dec.bytes,
        dec.hash,
        a,
        b,
        c,
        d,
        e,
        f,
        g,
        h,
    );
    ExitCode::from(u8::from(!passed))
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let (codec_name, codec, guid) = match (args.next().as_deref(), args.next()) {
        (None, None) => ("h264", H264, H264_GUID),
        (Some(arg), None) if arg == "--hevc" => ("hevc", HEVC, HEVC_GUID),
        _ => {
            eprintln!("usage: {} [--hevc]", program.to_string_lossy());
            return 2.into();
        }
    };
    let Ok(lib) = VideoLibrary::open_path(c"libcuda.so.1", true) else {
        println!(r#"{{"passed":false,"error":"dlopen_libcuda"}}"#);
        return 1.into();
    };
    let Ok(cuda) = Cuda::load(&lib) else {
        println!(r#"{{"passed":false,"error":"missing_cuda_symbols"}}"#);
        return 1.into();
    };
    let mut device = 0;
    let mut context = ptr::null_mut();
    let mut name = [0 as c_char; 128];
    let mut rc = unsafe { (cuda.init)(0) };
    if rc == 0 {
        rc = unsafe { (cuda.device)(&mut device, 0) };
    }
    if rc == 0 {
        unsafe {
            if (cuda.name)(name.as_mut_ptr(), name.len() as i32, device) != 0 {
                name[0] = 0;
            }
            name[name.len() - 1] = 0;
            rc = (cuda.create)(&mut context, 0, device);
        }
    }
    if rc != 0 {
        println!(r#"{{"passed":false,"error":"cuda_init","cu_rc":{rc}}}"#);
        return 1.into();
    }

    let encoded = encode_probe(context, guid);
    let decoded = decode_probe(context, cuda.download, codec, &encoded.bytes);
    let context_destroy_rc = unsafe { (cuda.destroy)(context) };
    let name: Vec<_> = name
        .into_iter()
        .take_while(|&byte| byte != 0)
        .map(|byte| byte as u8)
        .collect();
    report(
        codec_name,
        &String::from_utf8_lossy(&name),
        &encoded,
        &decoded,
        context_destroy_rc,
    )
}
