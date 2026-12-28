// SPDX-License-Identifier: MIT
//! NVDEC and NVENC capability checks with NVLink and PCIe telemetry.
//! Build: rustc --edition=2024 -O tools/cuda_nvdec_nvenc_nvlink_parity.rs -o target/hardware-hello/cuda-nvdec-nvenc-nvlink-parity

mod cuda_uvm_probe;
#[cfg_attr(nv_rs_media_fixture, allow(dead_code))]
mod cuda_video_abi;
#[cfg(nv_rs_media_fixture)]
#[path = "../tests/offline/media_encoder_caps.rs"]
mod media_encoder_caps;

#[cfg(nv_rs_media_fixture)]
use media_encoder_caps::{Library, Library as VideoLibrary};
#[cfg(not(nv_rs_media_fixture))]
use {
    cuda_uvm_probe::Library,
    cuda_video_abi::VideoLibrary,
    std::{
        ffi::{c_int, c_ulong},
        fs::{File, OpenOptions},
        io,
        os::fd::AsRawFd,
    },
};

use cuda_uvm_probe::{entry_points, Context, Device, Status};
use cuda_video_abi::{
    structure_version, DecodeCreate, Decoder, EncodeFunctions, Encoder, Guid, OpenEncoder, Rect,
    VideoLock, CHROMA_420, H264, H264_GUID, HEVC, HEVC_GUID, NV12,
};
use std::{env, ffi::c_char, process::ExitCode, ptr};

entry_points! {
    Cuda {
        init: fn(u32) = c"cuInit";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        name: fn(*mut c_char, i32, Device) = c"cuDeviceGetName";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
    }
}

macro_rules! symbol {
    ($lib:expr, $name:literal, $signature:ty) => {
        $lib.symbol($name).ok().map(|symbol| {
            // This symbol is paired with its native driver API declaration.
            unsafe { std::mem::transmute::<*mut std::ffi::c_void, $signature>(symbol.as_ptr()) }
        })
    };
}

#[repr(C)]
#[derive(Default)]
struct DecodeCaps {
    codec: i32,
    chroma: i32,
    bit_depth: u32,
    reserved1: [u32; 3],
    supported: u8,
    decoder_count: u8,
    format_mask: u16,
    max_width: u32,
    max_height: u32,
    max_macroblocks: u32,
    min_width: u16,
    min_height: u16,
    supports_histogram: u8,
    histogram_counter_bits: u8,
    histogram_bins: u16,
    reserved3: [u32; 10],
}

const _: () = assert!(size_of::<DecodeCaps>() == 88);

const DEC_QUERIES: [(&str, i32, u32); 5] = [
    ("h264_8bit", H264, 0),
    ("hevc_8bit", HEVC, 0),
    ("hevc_10bit", HEVC, 2),
    ("hevc_12bit", HEVC, 4),
    ("vp9_8bit", 10, 0),
];

struct DecReport {
    loaded: bool,
    lock: Status,
    create: Status,
    destroy: Status,
    lock_destroy: Status,
    caps: [(Status, DecodeCaps); DEC_QUERIES.len()],
}

impl Default for DecReport {
    fn default() -> Self {
        Self {
            loaded: false,
            lock: -1,
            create: -1,
            destroy: -1,
            lock_destroy: -1,
            caps: std::array::from_fn(|_| (-1, DecodeCaps::default())),
        }
    }
}

impl DecReport {
    fn passed(&self) -> bool {
        self.loaded
            && [self.lock, self.create, self.destroy, self.lock_destroy] == [0; 4]
            && self.caps.iter().all(|(rc, _)| *rc == 0)
    }
}

fn decoder_probe(context: Context) -> DecReport {
    let mut report = DecReport::default();
    let Ok(lib) = VideoLibrary::open_path(c"libnvcuvid.so.1", false) else {
        return report;
    };
    report.loaded = true;
    let get_caps = symbol!(
        lib,
        c"cuvidGetDecoderCaps",
        unsafe extern "C" fn(*mut DecodeCaps) -> Status
    );
    let make_lock = symbol!(
        lib,
        c"cuvidCtxLockCreate",
        unsafe extern "C" fn(*mut VideoLock, Context) -> Status
    );
    let drop_lock = symbol!(
        lib,
        c"cuvidCtxLockDestroy",
        unsafe extern "C" fn(VideoLock) -> Status
    );
    let create = symbol!(
        lib,
        c"cuvidCreateDecoder",
        unsafe extern "C" fn(*mut Decoder, *mut DecodeCreate) -> Status
    );
    let destroy = symbol!(
        lib,
        c"cuvidDestroyDecoder",
        unsafe extern "C" fn(Decoder) -> Status
    );

    for ((rc, caps), (_, codec, bit_depth)) in report.caps.iter_mut().zip(DEC_QUERIES) {
        caps.codec = codec;
        caps.chroma = CHROMA_420;
        caps.bit_depth = bit_depth;
        *rc = get_caps.map_or(-999, |query| unsafe { query(caps) });
    }
    let mut lock = ptr::null_mut();
    report.lock = make_lock.map_or(-999, |make| unsafe { make(&mut lock, context) });
    if report.lock == 0 && !lock.is_null() {
        let area = Rect {
            right: 256,
            bottom: 256,
            ..Rect::default()
        };
        let mut params = DecodeCreate {
            width: 256,
            height: 256,
            decode_surfaces: 4,
            codec: H264,
            chroma: CHROMA_420,
            max_width: 256,
            max_height: 256,
            display: area,
            output_format: NV12,
            target_width: 256,
            target_height: 256,
            output_surfaces: 2,
            lock,
            target: area,
            ..Default::default()
        };
        let mut decoder = ptr::null_mut();
        report.create = create.map_or(-999, |make| unsafe { make(&mut decoder, &mut params) });
        if report.create == 0 && !decoder.is_null() {
            report.destroy = destroy.map_or(-999, |release| unsafe { release(decoder) });
        }
        report.lock_destroy = drop_lock.map_or(-999, |release| unsafe { release(lock) });
    }
    report
}

#[repr(C)]
struct EncodeCaps {
    version: u32,
    query: u32,
    reserved: [u32; 62],
}

const CAP_IDS: [(&str, u32); 6] = [
    ("max_bframes", 0),
    ("max_w", 16),
    ("max_h", 17),
    ("ten_bit", 39),
    ("min_w", 45),
    ("min_h", 46),
];

type Caps = [(u32, i32); CAP_IDS.len()];

struct EncReport {
    loaded: bool,
    max_version: u32,
    version_status: u32,
    instance_status: u32,
    open_status: u32,
    count_status: u32,
    count: u32,
    guids_status: u32,
    destroy_status: u32,
    guids: [Guid; 16],
    returned: usize,
    h264: Caps,
    hevc: Caps,
}

impl Default for EncReport {
    fn default() -> Self {
        Self {
            loaded: false,
            max_version: 0,
            version_status: 999,
            instance_status: 999,
            open_status: 999,
            count_status: 999,
            count: 0,
            guids_status: 999,
            destroy_status: 999,
            guids: [Guid::default(); 16],
            returned: 0,
            h264: [(999, -1); CAP_IDS.len()],
            hevc: [(999, -1); CAP_IDS.len()],
        }
    }
}

impl EncReport {
    fn has_codec(&self, guid: Guid) -> bool {
        self.guids[..self.returned].contains(&guid)
    }

    fn passed(&self) -> bool {
        let h264 = self.has_codec(H264_GUID);
        let hevc = self.has_codec(HEVC_GUID);
        self.loaded
            && (h264 || hevc)
            && (!h264 || self.h264.iter().all(|&(rc, _)| rc == 0))
            && (!hevc || self.hevc.iter().all(|&(rc, _)| rc == 0))
            && [
                self.version_status,
                self.instance_status,
                self.open_status,
                self.count_status,
                self.guids_status,
                self.destroy_status,
            ] == [0; 6]
    }
}

fn encoder_probe(context: Context) -> EncReport {
    let mut report = EncReport::default();
    let Ok(lib) = VideoLibrary::open_path(c"libnvidia-encode.so.1", false) else {
        return report;
    };
    report.loaded = true;
    let version = symbol!(
        lib,
        c"NvEncodeAPIGetMaxSupportedVersion",
        unsafe extern "C" fn(*mut u32) -> u32
    );
    let instance = symbol!(
        lib,
        c"NvEncodeAPICreateInstance",
        unsafe extern "C" fn(*mut EncodeFunctions) -> u32
    );
    report.version_status = version.map_or(999, |query| unsafe { query(&mut report.max_version) });
    if report.version_status != 0 {
        return report;
    }
    let api_version = (report.max_version >> 4) | ((report.max_version & 0xf) << 24);
    let mut functions = EncodeFunctions::new(api_version);
    report.instance_status = instance.map_or(999, |create| unsafe { create(&mut functions) });
    if report.instance_status != 0 {
        return report;
    }

    type Open = unsafe extern "C" fn(*mut OpenEncoder, *mut Encoder) -> u32;
    type Count = unsafe extern "C" fn(Encoder, *mut u32) -> u32;
    type Guids = unsafe extern "C" fn(Encoder, *mut Guid, u32, *mut u32) -> u32;
    type Query = unsafe extern "C" fn(Encoder, Guid, *mut EncodeCaps, *mut i32) -> u32;
    type Destroy = unsafe extern "C" fn(Encoder) -> u32;
    let table = functions.slots;
    if [29, 1, 4, 7, 27]
        .iter()
        .any(|&index| table[index].is_null())
    {
        return report;
    }
    unsafe {
        let open: Open = std::mem::transmute(table[29]);
        let count: Count = std::mem::transmute(table[1]);
        let guids: Guids = std::mem::transmute(table[4]);
        let query: Query = std::mem::transmute(table[7]);
        let destroy: Destroy = std::mem::transmute(table[27]);
        let mut encoder = ptr::null_mut();
        report.open_status = open(&mut OpenEncoder::cuda(api_version, context), &mut encoder);
        if report.open_status != 0 || encoder.is_null() {
            return report;
        }
        report.count_status = count(encoder, &mut report.count);
        if report.count_status == 0 && (1..=report.guids.len() as u32).contains(&report.count) {
            let capacity = report.count;
            let mut returned = 0;
            report.guids_status =
                guids(encoder, report.guids.as_mut_ptr(), capacity, &mut returned);
            if report.guids_status == 0 && returned == capacity {
                report.returned = returned as usize;
            }
        }
        for (index, (_, id)) in CAP_IDS.into_iter().enumerate() {
            let mut cap = EncodeCaps {
                version: structure_version(api_version, 1),
                query: id,
                reserved: [0; 62],
            };
            if report.has_codec(H264_GUID) {
                report.h264[index].0 =
                    query(encoder, H264_GUID, &mut cap, &mut report.h264[index].1);
            }
            if report.has_codec(HEVC_GUID) {
                report.hevc[index].0 =
                    query(encoder, HEVC_GUID, &mut cap, &mut report.hevc[index].1);
            }
        }
        report.destroy_status = destroy(encoder);
    }
    report
}

#[repr(C)]
#[derive(Default)]
struct RmAlloc {
    root: u32,
    parent: u32,
    object: u32,
    class: u32,
    params: u64,
    rights: u64,
    size: u32,
    flags: u32,
    status: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Default)]
struct RmControl {
    client: u32,
    object: u32,
    command: u32,
    flags: u32,
    params: u64,
    size: u32,
    status: u32,
}

#[repr(C)]
#[derive(Default)]
struct RmFree {
    root: u32,
    parent: u32,
    object: u32,
    status: u32,
}

const _: () = {
    assert!(size_of::<RmAlloc>() == 48);
    assert!(size_of::<RmControl>() == 32);
    assert!(size_of::<RmFree>() == 16);
};

#[cfg(not(nv_rs_media_fixture))]
unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

#[cfg(not(nv_rs_media_fixture))]
struct Rm(File);
#[cfg(nv_rs_media_fixture)]
struct Rm;

impl Rm {
    #[cfg(not(nv_rs_media_fixture))]
    fn ioctl<T>(&self, nr: u32, params: &mut T) -> Result<(), u32> {
        let request = (0xc0004600u32 | ((size_of::<T>() as u32) << 16) | nr) as c_ulong;
        if unsafe { ioctl(self.0.as_raw_fd(), request, ptr::from_mut(params)) } < 0 {
            Err(0xffff0000 | io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32)
        } else {
            Ok(())
        }
    }

    fn allocate<T>(
        &self,
        root: u32,
        parent: u32,
        object: u32,
        class: u32,
        params: Option<&mut T>,
    ) -> Result<u32, u32> {
        let (params, size) = params.map_or((0, 0), |params| {
            (
                ptr::from_mut(params).expose_provenance() as u64,
                size_of::<T>() as u32,
            )
        });
        let mut request = RmAlloc {
            root,
            parent,
            object,
            class,
            params,
            size,
            ..Default::default()
        };
        self.ioctl(0x2b, &mut request)?;
        if request.status == 0 {
            Ok(request.object)
        } else {
            Err(request.status)
        }
    }

    fn control<T>(&self, client: u32, object: u32, command: u32, params: &mut T) -> u32 {
        let mut request = RmControl {
            client,
            object,
            command,
            params: ptr::from_mut(params).expose_provenance() as u64,
            size: size_of::<T>() as u32,
            ..Default::default()
        };
        match self.ioctl(0x2a, &mut request) {
            Ok(()) => request.status,
            Err(status) => status,
        }
    }

    fn free(&self, root: u32, parent: u32, object: u32, first_error: &mut u32) {
        let mut params = RmFree {
            root,
            parent,
            object,
            status: 0,
        };
        let status = match self.ioctl(0x29, &mut params) {
            Ok(()) => params.status,
            Err(rc) => rc,
        };
        if *first_error == 0 {
            *first_error = status;
        }
    }
}

struct Telemetry {
    free_status: u32,
    caps_status: u32,
    caps: [u32; 12],
    link_status: u32,
    enabled_mask: u32,
    mask_length: u32,
    mask_bits: u64,
    bus_status: u32,
    bus: [u32; 10],
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            free_status: 0,
            caps_status: u32::MAX,
            caps: [0; 12],
            link_status: u32::MAX,
            enabled_mask: 0,
            mask_length: 0,
            mask_bits: 0,
            bus_status: u32::MAX,
            bus: [0; 10],
        }
    }
}

impl Telemetry {
    fn passed(&self) -> bool {
        [
            self.caps_status,
            self.link_status,
            self.bus_status,
            self.free_status,
        ] == [0; 4]
    }

    fn read(&mut self, rm: &Rm, client: u32, subdevice: u32) {
        self.caps_status = rm.control(client, subdevice, 0x20803001, &mut self.caps);
        let mut status = [0u64; 1668];
        self.link_status = rm.control(client, subdevice, 0x20803002, &mut status);
        self.enabled_mask = u32::from_ne_bytes(status[0].to_ne_bytes()[..4].try_into().unwrap());
        self.mask_length = u32::from_ne_bytes(status[1].to_ne_bytes()[..4].try_into().unwrap());
        self.mask_bits = status[2];
        let mut bus = [0u32; 105];
        let indices = [0, 2, 3, 6, 7, 0xb, 0xf, 0x10, 0x2c, 0x2d];
        bus[0] = indices.len() as u32;
        for (i, index) in indices.into_iter().enumerate() {
            bus[1 + 2 * i] = index;
        }
        self.bus_status = rm.control(client, subdevice, 0x20801823, &mut bus);
        for (i, value) in self.bus.iter_mut().enumerate() {
            *value = bus[2 + 2 * i];
        }
    }
}

fn telemetry_probe() -> Telemetry {
    const DEVICE: u32 = 0x10001;
    const SUBDEVICE: u32 = 0x20001;
    #[repr(align(8))]
    struct DeviceParams([u8; 56]);
    let mut report = Telemetry::default();
    #[cfg(not(nv_rs_media_fixture))]
    let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/nvidiactl")
    else {
        return report;
    };
    #[cfg(not(nv_rs_media_fixture))]
    let rm = Rm(file);
    #[cfg(nv_rs_media_fixture)]
    let rm = Rm;
    let Ok(client) = rm.allocate(0, 0, 0, 0, None::<&mut ()>) else {
        return report;
    };
    if client == 0 {
        return report;
    }

    let mut ids = [u32::MAX; 96];
    if rm.control(client, client, 0x214, &mut ids) == 0 && ids[0] != u32::MAX {
        let mut attach = [u32::MAX; 33];
        attach[0] = ids[0];
        attach[32] = 0;
        if rm.control(client, client, 0x215, &mut attach) == 0
            && rm
                .allocate(
                    client,
                    client,
                    DEVICE,
                    0x80,
                    Some(&mut DeviceParams([0; 56]).0),
                )
                .is_ok()
        {
            if rm
                .allocate(client, DEVICE, SUBDEVICE, 0x2080, Some(&mut [0u32; 1]))
                .is_ok()
            {
                report.read(&rm, client, SUBDEVICE);
                rm.free(client, DEVICE, SUBDEVICE, &mut report.free_status);
            }
            rm.free(client, client, DEVICE, &mut report.free_status);
        }
    }
    rm.free(client, client, client, &mut report.free_status);
    report
}

fn print_list<T: std::fmt::Display>(values: &[T]) {
    for (i, value) in values.iter().enumerate() {
        if i != 0 {
            print!(",");
        }
        print!("{value}");
    }
}

fn print_caps(name: &str, caps: &Caps) {
    print!(r#","{name}":{{"#);
    for ((key, _), (rc, value)) in CAP_IDS.into_iter().zip(caps) {
        if key != "max_bframes" {
            print!(",");
        }
        print!(r#""{key}":[{rc},{value}]"#);
    }
    print!("}}");
}

fn report(
    device: &str,
    dec: &DecReport,
    enc: &EncReport,
    rm: &Telemetry,
    ctx_destroy_rc: Status,
) -> bool {
    let passed = ctx_destroy_rc == 0 && dec.passed() && enc.passed() && rm.passed();
    print!(
        r#"{{"passed":{passed},"device":"{device}","ctx_destroy_rc":{ctx_destroy_rc},"rm_free_rc":{},"nvdec":{{"loaded":{},"lock_rc":{},"create_rc":{},"destroy_rc":{},"lock_destroy_rc":{},"caps":{{"#,
        rm.free_status, dec.loaded, dec.lock, dec.create, dec.destroy, dec.lock_destroy,
    );
    for (i, ((name, _, _), (rc, caps))) in DEC_QUERIES.into_iter().zip(&dec.caps).enumerate() {
        if i != 0 {
            print!(",");
        }
        print!(
            concat!(
                r#""{}":{{"rc":{},"supported":{},"num_nvdecs":{},"out_mask":{},"#,
                r#""max_w":{},"max_h":{},"max_mb":{},"min_w":{},"min_h":{}}}"#,
            ),
            name,
            rc,
            caps.supported,
            caps.decoder_count,
            caps.format_mask,
            caps.max_width,
            caps.max_height,
            caps.max_macroblocks,
            caps.min_width,
            caps.min_height,
        );
    }
    print!(
        concat!(
            r#"}}}},"nvenc":{{"loaded":{},"max_ver_rc":{},"max_ver":{},"create_inst_rc":{},"open_rc":{},"#,
            r#""guid_count_rc":{},"guid_count":{},"guids_rc":{},"destroy_rc":{},"guids":["#,
        ),
        enc.loaded,
        enc.version_status,
        enc.max_version,
        enc.instance_status,
        enc.open_status,
        enc.count_status,
        enc.count,
        enc.guids_status,
        enc.destroy_status,
    );
    for (i, guid) in enc.guids[..enc.returned].iter().enumerate() {
        if i != 0 {
            print!(",");
        }
        print!(r#""{guid}""#);
    }
    print!("]");
    print_caps("h264_caps", &enc.h264);
    print_caps("hevc_caps", &enc.hevc);
    print!(
        r#"}},"nvlink":{{"caps_rc":{},"caps_words":["#,
        rm.caps_status
    );
    print_list(&rm.caps);
    print!(
        r#"],"status_rc":{},"status_enabled_mask":{},"status_mask_len":{},"status_mask_bits":{}}},"bus":{{"rc":{},"vals":["#,
        rm.link_status, rm.enabled_mask, rm.mask_length, rm.mask_bits, rm.bus_status,
    );
    print_list(&rm.bus);
    println!("]}}}}");
    passed
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    if args.next().is_some() {
        eprintln!("usage: {}", program.to_string_lossy());
        return 2.into();
    }
    let lib = match VideoLibrary::open_path(c"libcuda.so.1", true) {
        Ok(lib) => lib,
        Err(error) => {
            eprintln!("dlopen(libcuda.so.1) failed: {error}");
            return 1.into();
        }
    };
    let Ok(cuda) = Cuda::load(&lib) else {
        println!(r#"{{"passed":false,"error":"missing_cuda_symbols"}}"#);
        return 1.into();
    };
    let mut dev = 0;
    let mut context = ptr::null_mut();
    let mut name = [0 as c_char; 128];
    let mut rc = unsafe { (cuda.init)(0) };
    if rc == 0 {
        rc = unsafe { (cuda.device)(&mut dev, 0) };
    }
    if rc == 0 {
        rc = unsafe { (cuda.name)(name.as_mut_ptr(), name.len() as i32, dev) };
    }
    if rc == 0 {
        rc = unsafe { (cuda.create)(&mut context, 0, dev) };
    }
    if rc != 0 {
        println!(r#"{{"passed":false,"error":"cuda_init_failed","cu_rc":{rc}}}"#);
        return 1.into();
    }

    let dec = decoder_probe(context);
    let enc = encoder_probe(context);
    let rm = telemetry_probe();
    let ctx_destroy_rc = unsafe { (cuda.destroy)(context) };
    let name: Vec<_> = name
        .into_iter()
        .take_while(|&byte| byte != 0)
        .map(|byte| byte as u8)
        .collect();
    ExitCode::from(u8::from(!report(
        &String::from_utf8_lossy(&name),
        &dec,
        &enc,
        &rm,
        ctx_destroy_rc,
    )))
}
