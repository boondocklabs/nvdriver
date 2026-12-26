// SPDX-License-Identifier: MIT
//! LD_PRELOAD capture of the calling process's NVIDIA and opt-in DRM ioctls.
//! t_ns is the CLOCK_MONOTONIC start in nanoseconds, comparable across
//! processes in the same time namespace during the same boot.
//! Build: rustc --edition=2024 --crate-type=cdylib -O nv_ioctl_capture.rs -o nv_ioctl_capture.so

use std::{
    env,
    ffi::{c_char, c_int, c_long, c_ulong, c_void},
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::unix::ffi::OsStrExt,
    ptr,
    sync::{Mutex, OnceLock},
};

const RTLD_NEXT: *mut c_void = ptr::without_provenance_mut(usize::MAX);
const ENOSYS: c_int = 38;
const TOP_LIMIT: usize = 1024;
const PARAM_LIMIT: usize = 16 << 20;
const CAPTURE_GRANULE: usize = 4096;

type RealIoctl = unsafe extern "C" fn(c_int, c_ulong, ...) -> c_int;

#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}

#[repr(C)]
#[derive(Default)]
struct Timespec {
    seconds: c_long,
    nanos: c_long,
}

fn monotonic_ns() -> Option<u64> {
    const CLOCK_MONOTONIC: c_int = 1;
    let mut ts = Timespec::default();
    // SAFETY: ts is writable for the duration of this Linux libc call.
    if unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) } != 0 {
        return None;
    }
    u64::try_from(ts.seconds)
        .ok()?
        .checked_mul(1_000_000_000)?
        .checked_add(u64::try_from(ts.nanos).ok()?)
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn __errno_location() -> *mut c_int;
    fn getpid() -> c_int;
    fn gettid() -> c_int;
    fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
    fn process_vm_readv(
        pid: c_int,
        local: *const IoVec,
        local_count: c_ulong,
        remote: *const IoVec,
        remote_count: c_ulong,
        flags: c_ulong,
    ) -> c_long;
}

struct Capture {
    file: BufWriter<File>,
    sequence: c_ulong,
}

static REAL: OnceLock<Option<RealIoctl>> = OnceLock::new();
static OUTPUT: OnceLock<Option<Mutex<Capture>>> = OnceLock::new();

fn output() -> Option<&'static Mutex<Capture>> {
    OUTPUT
        .get_or_init(|| {
            let path = env::var_os("NV_CAPTURE_OUT").unwrap_or_else(|| "/dev/stderr".into());
            let file = OpenOptions::new()
                .append(true)
                .create(true)
                .open(path)
                .ok()?;
            Some(Mutex::new(Capture {
                file: BufWriter::with_capacity(64 << 10, file),
                sequence: 0,
            }))
        })
        .as_ref()
}

fn device_path(fd: c_int) -> Option<Vec<u8>> {
    if fd < 0 {
        return None;
    }
    let path = fs::read_link(format!("/proc/self/fd/{fd}")).ok()?;
    let raw = path.as_os_str().as_bytes();
    let path = &raw[..raw.len().min(127)];
    if path.starts_with(b"/dev/nvidia")
        || (path.starts_with(b"/dev/dri/") && env::var_os("NV_CAPTURE_DRM").is_some())
    {
        Some(path.to_vec())
    } else {
        None
    }
}

/// Copy from the process with a kernel-mediated read. An unreadable page ends
/// the snapshot without dereferencing any of the intercepted addresses in Rust.
fn snapshot(address: usize, dest: &mut [u8]) -> usize {
    if address == 0 {
        return 0;
    }
    let mut done = 0;
    while done < dest.len() {
        let Some(source) = address.checked_add(done) else {
            break;
        };
        let step = (CAPTURE_GRANULE - (source & (CAPTURE_GRANULE - 1))).min(dest.len() - done);
        let local = IoVec {
            base: dest[done..].as_mut_ptr().cast(),
            len: step,
        };
        let remote = IoVec {
            base: ptr::without_provenance_mut(source),
            len: step,
        };
        let read = unsafe { process_vm_readv(getpid(), &local, 1, &remote, 1, 0) };
        if read != step as c_long {
            break;
        }
        done += step;
    }
    done
}

struct Parameters {
    address: usize,
    requested: u64,
    before: Vec<u8>,
    after: Vec<u8>,
}

impl Parameters {
    fn capture(address: usize, requested: u64) -> Self {
        let size = requested.min(PARAM_LIMIT as u64) as usize;
        let mut before = Vec::new();
        let mut after = Vec::new();
        // Reserve both snapshots before forwarding the ioctl. Allocation
        // failure records an empty pair without changing the call's errno.
        if before.try_reserve_exact(size).is_ok() && after.try_reserve_exact(size).is_ok() {
            before.resize(size, 0);
            after.resize(size, 0);
            let read = snapshot(address, &mut before);
            before.truncate(read);
        }
        Self {
            address,
            requested,
            before,
            after,
        }
    }

    fn finish(&mut self) {
        let read = snapshot(self.address, &mut self.after);
        self.after.truncate(read);
    }
}

#[derive(Clone, Copy)]
struct UvmLayout {
    size: usize,
    status: usize,
}

impl UvmLayout {
    fn for_request(device: &[u8], abi: Option<&str>, code: c_ulong) -> Option<Self> {
        if !matches!(device, b"/dev/nvidia-uvm" | b"/dev/nvidia-rs-uvm")
            || !matches!(abi, Some("580" | "620"))
        {
            return None;
        }
        let (size, status) = match code {
            0x30000001 => (16, 8),
            0x17 | 0x18 if abi == Some("580") => (16, 8),
            0x19 => (32, 28),
            0x1a | 0x26 => (20, 16),
            0x1b => (56, 48),
            0x21 => (9264, 9260),
            0x25 => (40, 36),
            0x27 | 0x4b => (8, 4),
            0x41 => (40, 32),
            0x44 => (9248, 9240),
            0x46 => (24, 20),
            0x48 | 0x49 => (24, 16),
            // FREE and UNREGISTER_CHANNEL can vary between open files.
            _ => return None,
        };
        Some(Self { size, status })
    }

    fn cap(self) -> usize {
        self.size.min(512)
    }

    fn read_status(self, rc: c_int, after: &[u8], address: usize) -> Option<u32> {
        if rc != 0 || after.len() != self.cap() {
            return None;
        }
        let mut bytes = [0; 4];
        if let Some(field) = after.get(self.status..self.status + 4) {
            bytes.copy_from_slice(field);
        } else if snapshot(address.checked_add(self.status)?, &mut bytes) != 4 {
            return None;
        }
        Some(u32::from_ne_bytes(bytes))
    }
}

struct Request {
    code: c_ulong,
    kind: u8,
    number: u8,
    bytes: usize,
}

impl Request {
    fn new(code: c_ulong) -> Self {
        Self {
            code,
            kind: (code >> 8) as u8,
            number: code as u8,
            bytes: ((code >> 16) & 0x3fff) as usize,
        }
    }

    fn capture_size(&self) -> usize {
        match self.kind {
            b'F' | b'd' | b'm' => self.bytes.min(TOP_LIMIT),
            // The UVM request number does not carry a structure size.
            _ => 512,
        }
    }

    /// Only follow known RM list layouts. The R580 limits also apply
    /// when the caller has not selected an ABI.
    fn control_list(
        &self,
        top: &[u8],
        size: u64,
        params: &[u8],
        abi: Option<&str>,
    ) -> Option<(usize, u64)> {
        if (self.kind, self.number) != (b'F', 0x2a) || size != 16 || params.len() != 16 {
            return None;
        }
        let command = u32::from_le_bytes(top.get(8..12)?.try_into().ok()?);
        let count = u32::from_le_bytes(params[..4].try_into().ok()?);
        let address = u64::from_le_bytes(params[8..].try_into().ok()?);
        let (r580, r620, stride) = match command {
            0x801104 => (0x3a, 0x3f, 8),
            0x801102 | 0x801301 | 0x801401 | 0x801701 => (64, 64, 1),
            0x20800101 => (0x46, 0x49, 8),
            _ => return None,
        };
        let limit = if abi == Some("620") { r620 } else { r580 };
        if address == 0 || !(1..=limit).contains(&count) {
            return None;
        }
        Some((usize::try_from(address).ok()?, u64::from(count) * stride))
    }

    fn nested(&self, args: &[u8]) -> Option<(usize, u64)> {
        let u32_at = |offset: usize| -> u64 {
            u32::from_le_bytes(
                args[offset..offset + 4]
                    .try_into()
                    .expect("checked parameter field"),
            ) as u64
        };
        let u64_at = |offset: usize| {
            u64::from_le_bytes(
                args[offset..offset + 8]
                    .try_into()
                    .expect("checked pointer field"),
            )
        };
        let (address, bytes) = match (self.kind, self.number) {
            (b'F', 0x2a) if args.len() >= 28 => (u64_at(16), u32_at(24)),
            (b'F', 0x2b) if self.bytes >= 48 && args.len() >= 36 => (u64_at(16), u32_at(32)),
            (b'F', 0x2b) if self.bytes < 48 && args.len() >= 28 => (u64_at(16), u32_at(24)),
            (b'm', 0) if args.len() >= 16 => (u64_at(8), u32_at(4)),
            (b'd', 0x41 | 0x49 | 0x4d | 0x54) if args.len() >= 24 => (u64_at(8), u64_at(16)),
            _ => return None,
        };
        // NV0005_ALLOC_PARAMETERS has a fixed layout when RM_ALLOC omits
        // paramsSize. Both allocation headers put the class at byte 12.
        let bytes = match (self.kind, self.number, bytes) {
            (b'F', 0x2b, 0) if matches!(u32_at(12), 0x05 | 0x79) => 24,
            // R580 CUDA omits paramsSize for NV_MEMORY_ALLOCATION_PARAMS.
            (b'F', 0x2b, 0) if self.bytes == 48 && u32_at(12) == 0x40 => 128,
            _ => bytes,
        };
        (address != 0 && bytes != 0).then_some((address as usize, bytes))
    }
}

fn write_hex(file: &mut impl Write, data: &[u8]) -> io::Result<()> {
    const NIBBLES: &[u8; 16] = b"0123456789abcdef";
    let mut out = [0; 2048];
    for chunk in data.chunks(out.len() / 2) {
        for (byte, slot) in chunk.iter().zip(out.chunks_exact_mut(2)) {
            slot[0] = NIBBLES[usize::from(byte >> 4)];
            slot[1] = NIBBLES[usize::from(byte & 15)];
        }
        file.write_all(&out[..chunk.len() * 2])?;
    }
    Ok(())
}

fn write_path(file: &mut impl Write, path: &[u8]) -> io::Result<()> {
    for &byte in path {
        match byte {
            b'"' | b'\\' => file.write_all(&[b'\\', byte])?,
            0..=0x1f => write!(file, "\\u{byte:04x}")?,
            _ => file.write_all(&[byte])?,
        }
    }
    Ok(())
}

fn complete_list(p: &Parameters) -> bool {
    p.before.len() as u64 == p.requested && p.after.len() as u64 == p.requested
}

fn record(
    output: &Mutex<Capture>,
    dev: &[u8],
    request: &Request,
    (rc, errno, status): (c_int, c_int, Option<u32>),
    (t_ns, dur_ns): (u64, u64),
    (before, after): (&[u8], &[u8]),
    (nested, list): (Option<&Parameters>, Option<&Parameters>),
) -> io::Result<()> {
    let mut output = output.lock().unwrap_or_else(|error| error.into_inner());
    let sequence = output.sequence;
    output.sequence = sequence.wrapping_add(1);

    let file = &mut output.file;
    let tid = unsafe { gettid() };
    write!(
        file,
        r#"{{"seq":{sequence},"tid":{tid},"t_ns":{t_ns},"dur_ns":{dur_ns},"dev":""#
    )?;
    write_path(file, dev)?;
    write!(
        file,
        r#"","request":"0x{:x}","nr":"0x{:x}","rc":{rc},"errno":{errno},"in":""#,
        request.code, request.number,
    )?;
    write_hex(file, before)?;
    file.write_all(br#"","out":""#)?;
    write_hex(file, after)?;
    file.write_all(b"\"")?;
    if let Some(params) = nested {
        file.write_all(br#","pin":""#)?;
        write_hex(file, &params.before)?;
        file.write_all(br#"","pout":""#)?;
        write_hex(file, &params.after)?;
        file.write_all(b"\"")?;
        let requested = params.requested;
        let (input, output) = (params.before.len(), params.after.len());
        if input as u64 != requested || output as u64 != requested {
            write!(
                file,
                r#","param_truncated":true,"param_size":{requested},"param_kept_in":{input},"param_kept_out":{output}"#
            )?;
        }
    }
    if let Some(list) = list.filter(|p| complete_list(p)) {
        file.write_all(br#","pin2":""#)?;
        write_hex(file, &list.before)?;
        file.write_all(br#"","pout2":""#)?;
        write_hex(file, &list.after)?;
        file.write_all(b"\"")?;
    }
    if let Some(status) = status {
        write!(file, r#","rm_status":{status}"#)?;
    }
    writeln!(file, "}}")?;
    file.flush()
}

/// Forwards the calling process's ioctl with the original C calling convention.
///
/// # Safety
/// The argument list and request must satisfy the platform ioctl ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ioctl(fd: c_int, code: c_ulong, mut args: ...) -> c_int {
    let errno = unsafe { __errno_location() };
    let incoming_errno = unsafe { errno.read() };
    let address = unsafe { args.next_arg::<*mut c_void>() };
    let real = REAL.get_or_init(|| {
        let symbol = unsafe { dlsym(RTLD_NEXT, c"ioctl".as_ptr()) };
        (!symbol.is_null())
            .then(|| unsafe { std::mem::transmute::<*mut c_void, RealIoctl>(symbol) })
    });
    let Some(real) = real else {
        unsafe { errno.write(ENOSYS) };
        return -1;
    };
    let Some((dev, output)) =
        device_path(fd).and_then(|path| output().map(|output| (path, output)))
    else {
        unsafe { errno.write(incoming_errno) };
        return unsafe { real(fd, code, address) };
    };

    let request = Request::new(code);
    let abi = env::var("NV_CAPTURE_UVM_ABI").ok();
    let uvm = UvmLayout::for_request(&dev, abi.as_deref(), code);
    let cap = uvm.map_or_else(|| request.capture_size(), UvmLayout::cap);
    let mut before = [0; TOP_LIMIT];
    let mut after = [0; TOP_LIMIT];
    let before_len = snapshot(address.addr(), &mut before[..cap]);
    let mut nested = request
        .nested(&before[..before_len])
        .map(|(address, bytes)| Parameters::capture(address, bytes));

    let mut list = nested
        .as_ref()
        .and_then(|p| {
            request.control_list(
                &before[..before_len],
                p.requested,
                &p.before,
                abi.as_deref(),
            )
        })
        .map(|(address, bytes)| Parameters::capture(address, bytes));

    let start = monotonic_ns();
    unsafe { errno.write(incoming_errno) };
    let rc = unsafe { real(fd, code, address) };
    let returned_errno = unsafe { errno.read() };
    let duration = monotonic_ns()
        .zip(start)
        .and_then(|(end, begin)| end.checked_sub(begin))
        .unwrap_or_default();

    let after_len = snapshot(address.addr(), &mut after[..cap]);
    if let Some(params) = &mut nested {
        params.finish();
    }
    if let Some(list) = &mut list {
        list.finish();
    }
    let _ = record(
        output,
        &dev,
        &request,
        (
            rc,
            if rc < 0 { returned_errno } else { 0 },
            uvm.and_then(|layout| layout.read_status(rc, &after[..after_len], address.addr())),
        ),
        (start.unwrap_or_default(), duration),
        (&before[..before_len], &after[..after_len]),
        (nested.as_ref(), list.as_ref()),
    );
    unsafe { errno.write(returned_errno) };
    rc
}
