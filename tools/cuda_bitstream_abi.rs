// SPDX-License-Identifier: MIT
//! NVIDIA Video Codec SDK 11.1 encoder and CUVID parser layouts used by this probe.
use super::cuda_video_abi::Guid;
use std::ffi::{c_ulong, c_void};

pub type Sequence = unsafe extern "C" fn(*mut c_void, *mut VideoFormat) -> i32;
pub type Decode = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
pub type Display = unsafe extern "C" fn(*mut c_void, *mut DisplayInfo) -> i32;

#[repr(C)]
pub struct EncodeConfig {
    pub version: u32,
    pub profile_guid: Guid,
    pub gop_length: u32,
    pub frame_interval_p: i32,
    pub mono_chrome_encoding: u32,
    pub frame_field_mode: u32,
    pub mv_precision: u32,
    pub rc_params: [u32; 48],
    pub encode_codec_config: [u32; 320],
    pub reserved: [u32; 278],
    pub reserved2: [*mut c_void; 64],
}
impl Default for EncodeConfig {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct Preset {
    pub version: u32,
    pub preset_cfg: EncodeConfig,
    pub reserved1: [u32; 255],
    pub reserved2: [*mut c_void; 64],
}
impl Default for Preset {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct EncodeInit {
    pub version: u32,
    pub encode_guid: Guid,
    pub preset_guid: Guid,
    pub encode_width: u32,
    pub encode_height: u32,
    pub dar_width: u32,
    pub dar_height: u32,
    pub frame_rate_num: u32,
    pub frame_rate_den: u32,
    pub enable_encode_async: u32,
    pub enable_ptd: u32,
    pub flags: u32,
    pub priv_data_size: u32,
    pub reserved: u32,
    pub priv_data: *mut c_void,
    pub encode_config: *mut EncodeConfig,
    pub max_encode_width: u32,
    pub max_encode_height: u32,
    pub max_me_hint_counts_per_block: [u32; 8],
    pub tuning_info: u32,
    pub reserved1: [u32; 286],
    pub reserved2: [*mut c_void; 64],
}
impl Default for EncodeInit {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct InputBuffer {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub memory_heap: u32,
    pub buffer_fmt: u32,
    pub reserved: u32,
    pub input_buffer: *mut c_void,
    pub p_sys_mem_buffer: *mut c_void,
    pub reserved1: [u32; 57],
    pub reserved2: [*mut c_void; 63],
}
impl Default for InputBuffer {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct BitstreamBuffer {
    pub version: u32,
    pub size: u32,
    pub memory_heap: u32,
    pub reserved: u32,
    pub bitstream_buffer: *mut c_void,
    pub bitstream_buffer_ptr: *mut c_void,
    pub reserved1: [u32; 58],
    pub reserved2: [*mut c_void; 64],
}
impl Default for BitstreamBuffer {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct LockedInput {
    pub version: u32,
    pub flags: u32,
    pub input_buffer: *mut c_void,
    pub buffer_data_ptr: *mut c_void,
    pub pitch: u32,
    pub reserved1: [u32; 251],
    pub reserved2: [*mut c_void; 64],
}
impl Default for LockedInput {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct LockedBitstream {
    pub version: u32,
    pub flags: u32,
    pub output_bitstream: *mut c_void,
    pub slice_offsets: *mut u32,
    pub frame_idx: u32,
    pub hw_encode_status: u32,
    pub num_slices: u32,
    pub bitstream_size_in_bytes: u32,
    pub output_time_stamp: u64,
    pub output_duration: u64,
    pub bitstream_buffer_ptr: *mut c_void,
    pub picture_type: u32,
    pub picture_struct: u32,
    pub frame_avg_qp: u32,
    pub frame_satd: u32,
    pub ltr_frame_idx: u32,
    pub ltr_frame_bitmap: u32,
    pub reserved: [u32; 13],
    pub intra_mb_count: u32,
    pub inter_mb_count: u32,
    pub average_mvx: i32,
    pub average_mvy: i32,
    pub reserved1: [u32; 219],
    pub reserved2: [*mut c_void; 64],
}
impl Default for LockedBitstream {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct Picture {
    pub version: u32,
    pub input_width: u32,
    pub input_height: u32,
    pub input_pitch: u32,
    pub encode_pic_flags: u32,
    pub frame_idx: u32,
    pub input_time_stamp: u64,
    pub input_duration: u64,
    pub input_buffer: *mut c_void,
    pub output_bitstream: *mut c_void,
    pub completion_event: *mut c_void,
    pub buffer_fmt: u32,
    pub picture_struct: u32,
    pub picture_type: u32,
    pub tail: [u8; 4096],
}
impl Default for Picture {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}

#[repr(C)]
pub struct DisplayArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
pub struct Aspect {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct Signal {
    pub bytes: [u8; 4],
}

#[repr(C)]
pub struct VideoFormat {
    pub codec: i32,
    pub frame_rate: FrameRate,
    pub progressive_sequence: u8,
    pub bit_depth_luma_minus8: u8,
    pub bit_depth_chroma_minus8: u8,
    pub min_num_decode_surfaces: u8,
    pub coded_width: u32,
    pub coded_height: u32,
    pub display_area: DisplayArea,
    pub chroma_format: i32,
    pub bitrate: u32,
    pub display_aspect_ratio: Aspect,
    pub video_signal_description: Signal,
    pub seqhdr_data_length: u32,
}
impl Default for VideoFormat {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct DisplayInfo {
    pub picture_index: i32,
    pub progressive_frame: i32,
    pub top_field_first: i32,
    pub repeat_first_field: i32,
    pub timestamp: i64,
}
impl Default for DisplayInfo {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct Packet {
    pub flags: c_ulong,
    pub payload_size: c_ulong,
    pub payload: *const u8,
    pub timestamp: i64,
}
impl Default for Packet {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct Processing {
    pub progressive_frame: i32,
    pub second_field: i32,
    pub top_field_first: i32,
    pub unpaired_field: i32,
    pub reserved_flags: u32,
    pub reserved_zero: u32,
    pub raw_input_dptr: u64,
    pub raw_input_pitch: u32,
    pub raw_input_format: u32,
    pub raw_output_dptr: u64,
    pub raw_output_pitch: u32,
    pub reserved1: u32,
    pub output_stream: *mut c_void,
    pub reserved: [u32; 46],
    pub histogram_dptr: *mut u64,
    pub reserved2: [*mut c_void; 1],
}
impl Default for Processing {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct ParserParams {
    pub codec_type: i32,
    pub ul_max_num_decode_surfaces: u32,
    pub ul_clock_rate: u32,
    pub ul_error_threshold: u32,
    pub ul_max_display_delay: u32,
    pub annex_b: u32,
    pub u_reserved1: [u32; 4],
    pub p_user_data: *mut c_void,
    pub pfn_sequence_callback: Option<Sequence>,
    pub pfn_decode_picture: Option<Decode>,
    pub pfn_display_picture: Option<Display>,
    pub pfn_get_operating_point: *mut c_void,
    pub pfn_get_sei_msg: *mut c_void,
    pub pv_reserved2: [*mut c_void; 5],
    pub p_ext_video_info: *mut c_void,
}
impl Default for ParserParams {
    fn default() -> Self {
        // All fields are C scalars, nullable pointers, or aggregates of these fields.
        unsafe { std::mem::zeroed() }
    }
}

const _: () = {
    assert!(size_of::<EncodeConfig>() == 3136);
    assert!(size_of::<Preset>() == 4680);
    assert!(size_of::<EncodeInit>() == 1800);
    assert!(size_of::<InputBuffer>() == 776);
    assert!(size_of::<BitstreamBuffer>() == 776);
    assert!(size_of::<LockedInput>() == 1544);
    assert!(size_of::<LockedBitstream>() == 1544);
    assert!(size_of::<Picture>() == 4176);
    assert!(size_of::<VideoFormat>() == 64);
    assert!(size_of::<DisplayInfo>() == 24);
    assert!(size_of::<Packet>() == 32);
    assert!(size_of::<Processing>() == 264);
    assert!(size_of::<ParserParams>() == 136);
};
