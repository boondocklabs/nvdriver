// SPDX-License-Identifier: MIT
//! LD_PRELOAD capture of the calling process's NVIDIA and opt-in DRM ioctls.
//! t_ns is the CLOCK_MONOTONIC start in nanoseconds, comparable across
//! processes in the same time namespace during the same boot.
//! NV_CAPTURE_OUT accepts %p (PID) and %c (process name). Each child
//! configures its own output. NV_CAPTURE_UVM_ABI can be 580 or 620.
//! Build: rustc --edition=2024 --crate-type=cdylib -O nv_ioctl_capture.rs -o nv_ioctl_capture.so

use std::{
    env,
    ffi::{c_char, c_int, c_long, c_ulong, c_void, OsStr},
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::{
        fd::{AsRawFd, IntoRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::PathBuf,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, OnceLock,
    },
    time::{Duration, Instant},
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

mod rm_alloc_param_sizes;

const O_APPEND: c_int = 0o2000;
const O_NONBLOCK: c_int = 0o4000;
const O_NOFOLLOW: c_int = 0o400000;
const F_SETFL: c_int = 4;
const LOCK_EX: c_int = 2;
const LOCK_NB: c_int = 4;
const PTHREAD_CANCEL_DISABLE: c_int = 1;
const MAX_PATH: usize = 4095;
const LOCK_WAIT: Duration = Duration::from_secs(2);

type Hook = extern "C" fn();

unsafe extern "C" {
    fn pthread_atfork(prepare: Hook, parent: Hook, child: Hook) -> c_int;
    fn pthread_setcancelstate(state: c_int, old: *mut c_int) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn flock(fd: c_int, flags: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
}

static REAL: OnceLock<Option<RealIoctl>> = OnceLock::new();
static FORK_READY: AtomicBool = AtomicBool::new(false);
static OUTPUT: Mutex<Capture> = Mutex::new(Capture::new());
static mut FORK_GUARD: Option<MutexGuard<'static, Capture>> = None;

fn output() -> MutexGuard<'static, Capture> {
    OUTPUT.lock().unwrap_or_else(|error| error.into_inner())
}

extern "C" fn prepare_fork() {
    let guard = output();
    // SAFETY: OUTPUT serializes the prepare hooks. The matching after-hook
    // runs on the same thread, reads the slot and releases the guard.
    unsafe { (&raw mut FORK_GUARD).write(Some(guard)) };
}

extern "C" fn resume_parent() {
    // SAFETY: paired with prepare_fork, still holding OUTPUT.
    drop(unsafe { (&raw mut FORK_GUARD).replace(None) });
}

extern "C" fn reset_child() {
    // SAFETY: paired with prepare_fork, still holding OUTPUT. Defer all
    // allocation and destruction of the old configuration until a new call.
    if let Some(mut state) = unsafe { (&raw mut FORK_GUARD).replace(None) } {
        if let Some(fd) = state.active.take() {
            unsafe { close(fd) };
        }
        state.reset = true;
    }
}

extern "C" fn install_hooks() {
    let ok = unsafe { pthread_atfork(prepare_fork, resume_parent, reset_child) == 0 };
    FORK_READY.store(ok, Ordering::Release);
}

#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
static INSTALL: Hook = install_hooks;

type Identity = (u64, u64);

fn identity(info: &fs::Metadata) -> Identity {
    (info.dev(), info.ino())
}

struct Config {
    path: PathBuf,
    stderr: bool,
    per_process: bool,
}

impl Config {
    fn read() -> Result<Self, &'static str> {
        if !FORK_READY.load(Ordering::Acquire) {
            return Err("cannot register fork handlers; not capturing");
        }
        let raw = env::var_os("NV_CAPTURE_OUT").unwrap_or_else(|| "/dev/stderr".into());
        let stderr = raw == "/dev/stderr";
        let mut per_process = false;
        let mut path = if stderr {
            PathBuf::from("/proc/self/fd/2")
        } else if raw.as_bytes().contains(&b'%') {
            let comm = fs::read("/proc/self/comm").unwrap_or_default();
            let name = comm
                .split(|b| matches!(b, b'\n' | b'/' | 0))
                .next()
                .unwrap_or_default();
            let name = if name.iter().all(|b| *b == b'.') {
                b"unknown"
            } else {
                name
            };
            let pid = std::process::id().to_string();
            let mut text = raw.as_bytes();
            let mut expanded = Vec::new();
            while !text.is_empty() {
                let (part, used) = match text {
                    [b'%', b'p', ..] => {
                        per_process = true;
                        (pid.as_bytes(), 2)
                    }
                    [b'%', b'c', ..] => (name, 2),
                    _ => (&text[..1], 1),
                };
                if expanded.len() + part.len() > MAX_PATH {
                    return Err("NV_CAPTURE_OUT expands past 4095 bytes; not capturing");
                }
                expanded.extend_from_slice(part);
                text = &text[used..];
            }
            PathBuf::from(OsStr::from_bytes(&expanded))
        } else {
            PathBuf::from(raw)
        };
        if path.is_relative() {
            path = env::current_dir()
                .map_err(|_| "cannot resolve output directory")?
                .join(path);
        }
        if path.as_os_str().as_bytes().len() > MAX_PATH {
            return Err("absolute output path too long; not capturing");
        }
        Ok(Self {
            path,
            stderr,
            per_process,
        })
    }
}

struct Capture {
    config: Option<Config>,
    reset: bool,
    sequence: c_ulong,
    active: Option<c_int>,
    target: Option<Identity>,
    incomplete: Option<Identity>,
    timed_out: bool,
    warned_lock: bool,
    warned_write: bool,
}

impl Capture {
    const fn new() -> Self {
        Self {
            config: None,
            reset: true,
            sequence: 0,
            active: None,
            target: None,
            incomplete: None,
            timed_out: false,
            warned_lock: false,
            warned_write: false,
        }
    }

    fn configure(&mut self) -> Result<(), &'static str> {
        if self.reset {
            // A forked child must not append to an inherited torn record,
            // even when its expanded %p path aliases the same inode.
            *self = Self {
                reset: false,
                incomplete: self.incomplete,
                ..Self::new()
            };
            let config = Config::read()?;
            if self.incomplete.is_some() && !config.per_process {
                return Ok(());
            }
            if config.stderr {
                self.target = Some(identity(
                    &fs::metadata(&config.path).map_err(|_| "stderr is unavailable")?,
                ));
            }
            self.config = Some(config);
        }
        Ok(())
    }

    // Open per record: an application may close and reuse any fd between calls.
    fn open_record(&mut self) -> Option<File> {
        let config = self.config.as_ref()?;
        let file = OpenOptions::new()
            .append(true)
            .create(!config.stderr && self.target.is_none())
            .mode(0o600)
            .custom_flags(O_NONBLOCK | if config.stderr { 0 } else { O_NOFOLLOW })
            .open(&config.path)
            .ok()?;
        let info = file.metadata();
        self.verify(file, info)
    }

    fn verify(&mut self, file: File, info: io::Result<fs::Metadata>) -> Option<File> {
        let info = info.ok()?;
        if self.config.as_ref()?.stderr {
            // Only our reopened descriptor becomes blocking, never fd 2.
            if unsafe { fcntl(file.as_raw_fd(), F_SETFL, O_APPEND) } < 0 {
                return None;
            }
        } else if !info.is_file() {
            return None;
        }
        let id = identity(&info);
        if self.target.is_some_and(|previous| previous != id) || self.incomplete == Some(id) {
            return None;
        }
        self.incomplete = None;
        self.target = Some(id);
        Some(file)
    }
}

struct Record {
    file: File,
    rollback: bool,
    sequence: c_ulong,
}

impl Record {
    fn acquire() -> Option<Self> {
        let mut state = output();
        if let Err(reason) = state.configure() {
            drop(state);
            let _ = writeln!(io::stderr(), "nv_ioctl_capture: {reason}");
            return None;
        }
        let config = state.config.as_ref()?;
        let (per_process, stderr) = (config.per_process, config.stderr);
        let start = Instant::now();
        let wait = !state.timed_out;
        loop {
            let mut busy = true;
            if state.active.is_none() {
                let file = state.open_record()?;
                let fd = file.as_raw_fd();
                state.active = Some(fd);
                // Neither flock nor a possibly blocked write may delay fork.
                drop(state);
                let locked = unsafe { flock(fd, LOCK_EX | LOCK_NB) } == 0;
                if !locked {
                    busy = matches!(
                        io::Error::last_os_error().kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    );
                }
                state = output();
                if locked || (!busy && per_process) {
                    state.incomplete = state.target;
                    state.timed_out = false;
                    let sequence = state.sequence;
                    state.sequence = sequence.wrapping_add(1);
                    return Some(Self {
                        file,
                        rollback: locked && !stderr,
                        sequence,
                    });
                }
                drop(file);
                state.active = None;
            }
            if !busy || !wait || start.elapsed() >= LOCK_WAIT {
                state.timed_out = busy;
                let report = !state.warned_lock;
                state.warned_lock = true;
                drop(state);
                if report {
                    let _ = writeln!(io::stderr(), "nv_ioctl_capture: cannot lock the capture file; not capturing this call. Use %p in NV_CAPTURE_OUT for one file per process");
                }
                return None;
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(1));
            state = output();
        }
    }

    fn append(self, emit: impl FnOnce(&mut BufWriter<Counted>, c_ulong) -> io::Result<()>) {
        let start = self
            .rollback
            .then(|| self.file.metadata().map(|m| m.len()))
            .transpose();
        let mut out = BufWriter::with_capacity(
            64 << 10,
            Counted {
                file: self.file,
                written: 0,
            },
        );
        let mut failed = start.is_err()
            || emit(&mut out, self.sequence)
                .and_then(|_| out.flush())
                .is_err();
        // BufWriter's drop would retry a failed flush, invalidating the byte count.
        let (Counted { file, written }, _) = out.into_parts();
        let mut incomplete = failed && written != 0;
        if let Ok(Some(before)) = start {
            // Truncate only the suffix we own, never stderr or another writer's data.
            if incomplete
                && file
                    .metadata()
                    .is_ok_and(|m| m.len().checked_sub(before) == Some(written))
            {
                incomplete = file.set_len(before).is_err();
            }
        }
        let mut state = output();
        if unsafe { close(file.into_raw_fd()) } != 0 {
            failed = true;
            incomplete = true;
        }
        state.active = None;
        if !incomplete {
            state.incomplete = None;
        }
        let report = failed && !state.warned_write;
        state.warned_write |= failed;
        drop(state);
        if report {
            let _ = writeln!(
                io::stderr(),
                "nv_ioctl_capture: capture write failed; check the output for incomplete records"
            );
        }
    }
}

struct Counted {
    file: File,
    written: u64,
}

impl Write for Counted {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = self.file.write(data)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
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

    fn nested(&self, args: &[u8], abi: Option<&str>) -> Option<(usize, u64)> {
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
        // Both NVOS21 and NVOS64 put the class ID at byte 12.
        let bytes = match (self.kind, self.number, bytes) {
            (b'F', 0x2b, 0) => u64::from(rm_alloc_param_sizes::for_class(u32_at(12) as u32, abi)),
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
    file: &mut impl Write,
    sequence: c_ulong,
    dev: &[u8],
    request: &Request,
    (rc, errno, status): (c_int, c_int, Option<u32>),
    (t_ns, dur_ns): (u64, u64),
    (before, after): (&[u8], &[u8]),
    (nested, list): (Option<&Parameters>, Option<&Parameters>),
) -> io::Result<()> {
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
    writeln!(file, "}}")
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
    let Some(dev) = device_path(fd) else {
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
        .nested(&before[..before_len], abi.as_deref())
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
    let mut old = 0;
    if unsafe { pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, &mut old) } == 0 {
        if let Some(writer) = Record::acquire() {
            writer.append(|file, sequence| {
                record(
                    file,
                    sequence,
                    &dev,
                    &request,
                    (
                        rc,
                        if rc < 0 { returned_errno } else { 0 },
                        uvm.and_then(|layout| {
                            layout.read_status(rc, &after[..after_len], address.addr())
                        }),
                    ),
                    (start.unwrap_or_default(), duration),
                    (&before[..before_len], &after[..after_len]),
                    (nested.as_ref(), list.as_ref()),
                )
            });
        }
        unsafe { pthread_setcancelstate(old, ptr::null_mut()) };
    }
    unsafe { errno.write(returned_errno) };
    rc
}
