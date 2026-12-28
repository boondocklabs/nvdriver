// SPDX-License-Identifier: MIT
/* Guest userspace test of the Rust RM API nodes: the client-level slice and the device,
 * subdevice, BinaryApi and confidential-compute classes driven end to end through the
 * character devices, with the QEMU EDU function as the one bound GPU (the test module
 * gives it the PMC_BOOT_0 of a GV100). Expected values come from the original driver's
 * behaviour as recorded by tools/check_rmapi_binary.py (status codes, handle values,
 * reply layouts). */

use std::{
    ffi::{c_char, c_int, c_ulong, c_void, CStr},
    mem::{size_of, size_of_val},
    ptr::{self, from_mut, null_mut},
};

const NODE: &CStr = c"/dev/nvidia-rs-rmapi-ctl";
const GPU_NODE: &CStr = c"/dev/nvidia-rs-rmapi-gpu0";
const O_RDWR: c_int = 2;
const O_CLOEXEC: c_int = 0x80000;
const ENOENT: c_int = 2;
const EAGAIN: c_int = 11;
const EACCES: c_int = 13;
const EBUSY: c_int = 16;
const EINVAL: c_int = 22;
const ERANGE: c_int = 34;
const POLLIN: i16 = 1;
const POLLPRI: i16 = 2;
const PROT_NONE: c_int = 0;
const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
const MAP_SHARED: c_int = 1;
const MAP_PRIVATE: c_int = 2;
const MAP_ANONYMOUS: c_int = 0x20;
const MAP_FAILED: *mut u8 = ptr::without_provenance_mut(usize::MAX);
const SENTINEL: u32 = 0xdddddddd;

unsafe extern "C" {
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn mmap(
        address: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut u8;
    fn munmap(address: *mut u8, len: usize) -> c_int;
    fn mprotect(address: *mut u8, len: usize, prot: c_int) -> c_int;
    fn poll(fds: *mut PollFd, count: c_ulong, timeout: c_int) -> c_int;
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn _exit(status: c_int) -> !;
    fn __errno_location() -> *mut c_int;
}

#[repr(C)]
#[derive(Default)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Alloc {
    root: u32,
    parent: u32,
    object: u32,
    klass: u32,
    params: u64,
    rights: u64,
    size: u32,
    flags: u32,
    status: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LegacyAlloc {
    root: u32,
    parent: u32,
    object: u32,
    klass: u32,
    params: u64,
    size: u32,
    status: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Control {
    client: u32,
    object: u32,
    cmd: u32,
    flags: u32,
    params: u64,
    size: u32,
    status: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Free {
    root: u32,
    parent: u32,
    object: u32,
    status: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Card {
    valid: u8,
    pad: [u8; 3],
    domain: u32,
    bus: u8,
    slot: u8,
    function: u8,
    pad2: u8,
    vendor: u16,
    device: u16,
    gpu_id: u32,
    irq: u16,
    pad3: u16,
    reg: u64,
    reg_size: u64,
    fb: u64,
    fb_size: u64,
    minor: u32,
    name: [u8; 10],
    pad4: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Version {
    cmd: u32,
    reply: u32,
    text: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Transfer {
    cmd: u32,
    size: u32,
    pointer: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Memory {
    owner: u32,
    kind: u32,
    flags: u32,
    width: u32,
    height: u32,
    pitch: u32,
    attr: u32,
    attr2: u32,
    format: u32,
    compr: u32,
    zcull: u32,
    pad: u32,
    range_lo: u64,
    range_hi: u64,
    size: u64,
    alignment: u64,
    offset: u64,
    limit: u64,
    address: u64,
    ctag: u32,
    space: u32,
    internal: u32,
    tag: u32,
    node: u32,
    pad2: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MapMemory {
    client: u32,
    device: u32,
    memory: u32,
    pad: u32,
    offset: u64,
    length: u64,
    address: u64,
    status: u32,
    flags: u32,
    fd: i32,
    pad2: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UnmapMemory {
    client: u32,
    device: u32,
    memory: u32,
    pad: u32,
    address: u64,
    status: u32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BuildVersion {
    size: u32,
    pad: u32,
    pointers: [u64; 3],
    changelist: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Device {
    device: u32,
    share: u32,
    target_client: u32,
    target_device: u32,
    flags: u32,
    pad: u32,
    size: u64,
    start: u64,
    limit: u64,
    mode: u32,
    pad2: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct OsEvent {
    client: u32,
    device: u32,
    fd: u32,
    status: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Event {
    parent: u32,
    source: u32,
    klass: u32,
    index: u32,
    data: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ChannelList {
    count: u32,
    pad: u32,
    handles: u64,
    ids: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GraphicsInfo {
    count: u32,
    pad: u32,
    ptr: u64,
    pad2: [u32; 4],
}

impl Default for Version {
    fn default() -> Self {
        Self {
            cmd: 0,
            reply: 0,
            text: [0; 64],
        }
    }
}

fn esc(command: u8, size: usize) -> c_ulong {
    ((3 << 30) | (size << 16) | (usize::from(b'F') << 8) | usize::from(command)) as c_ulong
}

fn payload<T>(value: &mut T) -> *mut c_void {
    from_mut(value).cast()
}

// Full-size requests use the same ioctl encoding as the deliberately short requests below.
unsafe fn ioctl_value<T>(fd: i32, command: u8, value: &mut T) -> i32 {
    unsafe { ioctl(fd, esc(command, size_of::<T>()), payload(value)) }
}

fn errno() -> c_int {
    unsafe { *__errno_location() }
}

fn c_string_matches(buffer: &[u8], expected: &[u8]) -> bool {
    buffer.starts_with(expected) && buffer.get(expected.len()) == Some(&0)
}

fn control(
    fd: i32,
    client: u32,
    object: u32,
    cmd: u32,
    params: *mut c_void,
    size: usize,
) -> Result<u32, i32> {
    let mut request = Control {
        client,
        object,
        cmd,
        params: params.expose_provenance() as u64,
        size: size as u32,
        status: SENTINEL,
        ..Control::default()
    };
    let result = unsafe { ioctl(fd, esc(0x2a, size_of::<Control>()), payload(&mut request)) };
    if result == 0 {
        Ok(request.status)
    } else {
        Err(result)
    }
}

fn make(fd: i32, client: u32, parent: u32, object: u32, klass: u32, params: *mut c_void) -> u32 {
    let mut request = Alloc {
        root: client,
        parent,
        object,
        klass,
        params: params.expose_provenance() as u64,
        status: SENTINEL,
        ..Alloc::default()
    };
    if unsafe { ioctl(fd, esc(0x2b, size_of::<Alloc>()), payload(&mut request)) } != 0 {
        return u32::MAX;
    }
    request.status
}

// NV_ESC_RM_MAP_MEMORY places the mapping context on the target file.
fn map(
    fd: i32,
    client: u32,
    device: u32,
    memory: u32,
    offset: u64,
    length: u64,
    target: i32,
    request: &mut MapMemory,
) -> u32 {
    map_flags(
        fd, client, device, memory, offset, length, target, request, 0,
    )
}

fn map_flags(
    fd: i32,
    client: u32,
    device: u32,
    memory: u32,
    offset: u64,
    length: u64,
    target: i32,
    request: &mut MapMemory,
    flags: u32,
) -> u32 {
    *request = MapMemory {
        client,
        device,
        memory,
        offset,
        length,
        status: SENTINEL,
        fd: target,
        flags,
        ..MapMemory::default()
    };
    if unsafe { ioctl(fd, esc(0x4e, size_of::<MapMemory>()), payload(request)) } != 0 {
        return u32::MAX;
    }
    request.status
}

fn unmap(fd: i32, client: u32, device: u32, memory: u32, address: u64) -> u32 {
    let mut request = UnmapMemory {
        client,
        device,
        memory,
        address,
        status: SENTINEL,
        ..UnmapMemory::default()
    };
    if unsafe {
        ioctl(
            fd,
            esc(0x4f, size_of::<UnmapMemory>()),
            payload(&mut request),
        )
    } != 0
    {
        return u32::MAX;
    }
    request.status
}

// The workload's system memory request.
fn sysmem(
    fd: i32,
    client: u32,
    device: u32,
    handle: u32,
    owner: u32,
    kind: u32,
    size: u64,
    memory: &mut Memory,
) -> u32 {
    *memory = Memory {
        owner,
        kind,
        flags: 0xc001,
        attr: 0x3a000000,
        size,
        ..Memory::default()
    };
    make(fd, client, device, handle, 0x3e, payload(memory))
}

fn pattern(page: usize) -> u8 {
    (page * 7 + 1) as u8
}

/// Compare the same live RM mapping in both insertion modes. The VM init
/// script sends stdout to /dev/kmsg, where a write is a complete record.
mod batch {
    use super::*;
    use std::io::{self, Write};

    pub(super) const MODE: &CStr = c"/sys/module/nv_rs_edu_test/parameters/rmapi_guest_batch_pages";
    const FAIL: &CStr = c"/sys/module/nv_rs_edu_test/parameters/rmapi_guest_batch_fail";
    const O_WRONLY: c_int = 1;
    const CLOCK_MONOTONIC_RAW: c_int = 4;

    #[repr(C)]
    #[derive(Default)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }

    unsafe extern "C" {
        fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int;
        fn write(fd: c_int, data: *const c_void, size: usize) -> isize;
    }

    fn now() -> u64 {
        let mut time = Timespec::default();
        // SAFETY: the 64-bit guest ABI uses a pair of longs for timespec.
        if unsafe { clock_gettime(CLOCK_MONOTONIC_RAW, &mut time) } != 0 {
            return 0;
        }
        time.sec as u64 * 1_000_000_000 + time.nsec as u64
    }

    fn set(path: &CStr, enabled: bool) -> bool {
        let value = if enabled { b"1\n" } else { b"0\n" };
        // SAFETY: keep the descriptor and buffer live through this single write.
        unsafe {
            let fd = open(path.as_ptr(), O_WRONLY | O_CLOEXEC);
            if fd < 0 {
                return false;
            }
            let written = write(fd, value.as_ptr().cast(), value.len());
            close(fd) == 0 && written == value.len() as isize
        }
    }

    fn alias(fd: i32, pages: usize) -> Option<u64> {
        let size = pages * 4096;
        // SAFETY: verify every sampled byte inside this mapping before unmapping it.
        unsafe {
            let start = now();
            let data = mmap(null_mut(), size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
            let end = now();
            if data == MAP_FAILED {
                return None;
            }
            let valid = (0..pages)
                .all(|page| data.add(page * 4096 + page).read_volatile() == pattern(page));
            if munmap(data, size) != 0 || !valid || start == 0 || end <= start {
                return None;
            }
            Some(end - start)
        }
    }

    fn sample(fd: i32, pages: usize, enabled: bool) -> Option<u64> {
        if !set(MODE, enabled) {
            return None;
        }
        (0..8).try_fold(0u64, |total, _| total.checked_add(alias(fd, pages)?))
    }

    pub(super) fn benchmark(fd: i32) -> bool {
        println!("NV_RS_VM_PAGE_BATCH_BEGIN");
        for pages in [16, 512] {
            for pair in 0..16 {
                let mut times = [0; 2];
                let first = pair & 1;
                for mode in [first, first ^ 1] {
                    let Some(ns) = sample(fd, pages, mode == 1) else {
                        set(MODE, false);
                        return false;
                    };
                    times[mode] = ns;
                }
                println!(
                    r#"NV_RS_VM_PAGE_BATCH_PAIR {{"pages":{pages},"pair":{pair},"maps":8,"scalar_ns":{},"batch_ns":{}}}"#,
                    times[0], times[1]
                );
            }
        }
        if !set(MODE, true) {
            return false;
        }
        println!("NV_RS_VM_PAGE_BATCH_END");
        io::stdout().flush().is_ok()
    }

    pub(super) fn partial_failure(fd: i32) -> bool {
        if !set(FAIL, true) {
            return false;
        }
        // SAFETY: release a mapping if the injected failure did not fire.
        unsafe {
            let data = mmap(
                null_mut(),
                16 * 4096,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                fd,
                0,
            );
            if data != MAP_FAILED {
                munmap(data, 16 * 4096);
                return false;
            }
            if errno() != EAGAIN {
                return false;
            }
        }
        if alias(fd, 16).is_none() {
            return false;
        }
        println!("NV_RS_VM_BATCH_RETRY_PASS");
        true
    }
}

fn root(fd: i32, handle: &mut u32, status: &mut u32) -> i32 {
    let mut request = Alloc {
        status: SENTINEL,
        ..Alloc::default()
    };
    let result = unsafe { ioctl(fd, esc(0x2b, size_of::<Alloc>()), payload(&mut request)) };
    *handle = request.object;
    *status = request.status;
    if result == 0 && request.klass == 0x41 && request.root == 0 {
        0
    } else {
        -1
    }
}

/// Exercise the driver's actual file operations in the EDU guest. These
/// assertions are independent of the recorded RMAPI reply count.
mod gate {
    use super::*;
    use std::{
        fs::{self, OpenOptions},
        io::{self, Read, Write},
        os::fd::AsRawFd,
        thread,
        time::{Duration, Instant},
    };

    const PARAM: &str = "/sys/module/nv_rs_edu_test/parameters/entry_gate_closed";
    const TIMEOUT: Duration = Duration::from_secs(10);
    const TICK: Duration = Duration::from_millis(5);
    const SIGUSR1: c_int = 10;
    const SIGKILL: c_int = 9;
    const WNOHANG: c_int = 1;
    const EINTR: c_int = 4;

    unsafe extern "C" {
        fn signal(sig: c_int, handler: extern "C" fn(c_int)) -> usize;
        fn siginterrupt(sig: c_int, interrupt: c_int) -> c_int;
        fn kill(pid: c_int, sig: c_int) -> c_int;
    }

    extern "C" fn interrupt(_: c_int) {}

    fn set(closed: bool) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .open(PARAM)?
            .write_all(if closed { b"1\n" } else { b"0\n" })
    }

    fn version(fd: i32) -> i32 {
        let mut v = Version::default();
        v.text[..10].copy_from_slice(b"580.178.04");
        unsafe { ioctl_value(fd, 0xd2, &mut v) }
    }

    #[derive(Clone, Copy, Debug)]
    enum Call {
        GpuOpen,
        Release,
        Interrupt,
        Ioctl,
    }

    fn child(call: Call, fd: i32, mut report: io::PipeWriter) -> bool {
        // The guest is single threaded at fork. Use a distinct open file
        // description for release, so its last close runs in this process.
        unsafe {
            let own = match call {
                Call::Release => open(NODE.as_ptr(), O_RDWR | O_CLOEXEC),
                Call::Interrupt => {
                    if signal(SIGUSR1, interrupt) == usize::MAX || siginterrupt(SIGUSR1, 1) != 0 {
                        return false;
                    }
                    fd
                }
                _ => fd,
            };
            if own < 0 || report.write_all(b"R").is_err() {
                return false;
            }
            let passed = match call {
                Call::GpuOpen => {
                    open(GPU_NODE.as_ptr(), O_RDWR | O_CLOEXEC) == -1 && errno() == EAGAIN
                }
                Call::Release => close(own) == 0,
                Call::Interrupt => version(fd) == -1 && errno() == EINTR,
                Call::Ioctl => version(fd) == 0,
            };
            // Report before any close at exit can itself sleep in release.
            if report.write_all(b"D").is_err() || !passed {
                return false;
            }
            !matches!(call, Call::Ioctl) || (1..4000).all(|_| version(fd) == 0)
        }
    }

    struct Workers(Vec<(i32, io::PipeReader)>);

    impl Workers {
        fn start(&mut self, call: Call, fd: i32) -> io::Result<i32> {
            let (reader, writer) = io::pipe()?;
            let pid = unsafe { fork() };
            if pid < 0 {
                return Err(io::Error::last_os_error());
            }
            if pid == 0 {
                unsafe { _exit(i32::from(!child(call, fd, writer))) }
            }
            self.0.push((pid, reader));
            drop(writer);
            let reader = &self.0.last().unwrap().1;

            let ready = |timeout| {
                let mut p = PollFd {
                    fd: reader.as_raw_fd(),
                    events: POLLIN,
                    revents: 0,
                };
                unsafe { poll(&mut p, 1, timeout) }
            };
            let mut marker = [0];
            if ready(TIMEOUT.as_millis() as i32) != 1
                || (&*reader).read_exact(&mut marker).is_err()
                || marker != *b"R"
            {
                return Err(io::Error::other(format!(
                    "{call:?} worker did not reach call"
                )));
            }
            if matches!(call, Call::GpuOpen) {
                return Ok(pid);
            }

            let deadline = Instant::now() + TIMEOUT;
            let path = format!("/proc/{pid}/stat");
            while Instant::now() < deadline {
                let stat = fs::read_to_string(&path)?;
                if ready(0) != 0 {
                    return Err(io::Error::other(format!(
                        "{call:?} returned through closed gate"
                    )));
                }
                if matches!(
                    stat.rsplit_once(") ")
                        .and_then(|(_, rest)| rest.as_bytes().first()),
                    Some(b'S' | b'D')
                ) {
                    return Ok(pid);
                }
                thread::sleep(TICK);
            }
            Err(io::Error::other(format!("{call:?} worker did not sleep")))
        }

        fn finish(&mut self, interrupt: bool) -> io::Result<()> {
            let deadline = Instant::now() + TIMEOUT;
            while let Some(&(pid, _)) = self.0.last() {
                let mut status = 0;
                match unsafe { waitpid(pid, &mut status, WNOHANG) } {
                    -1 => return Err(io::Error::last_os_error()),
                    0 if Instant::now() >= deadline => {
                        return Err(io::Error::other("gate worker timed out"));
                    }
                    0 => {
                        if interrupt {
                            unsafe { kill(pid, SIGUSR1) };
                        }
                        thread::sleep(TICK);
                    }
                    _ => {
                        self.0.pop();
                        if status != 0 {
                            return Err(io::Error::other(format!("gate worker failed ({status})")));
                        }
                    }
                }
            }
            Ok(())
        }
    }

    impl Drop for Workers {
        fn drop(&mut self) {
            // Reopen first on every failure. An exiting process can wait in
            // release uninterruptibly, even after receiving SIGKILL.
            if set(false).is_err() {
                eprintln!("NV_RS_VM_RMAPI_FAIL could not reopen entry gate");
            }
            for &(pid, _) in &self.0 {
                unsafe { kill(pid, SIGKILL) };
            }
            while !self.0.is_empty() {
                let before = self.0.len();
                let _ = self.finish(false);
                if before == self.0.len() {
                    break;
                }
            }
        }
    }

    pub(super) fn check() -> io::Result<()> {
        let ctl = OpenOptions::new()
            .read(true)
            .write(true)
            .open(NODE.to_str().unwrap())?;
        let fd = ctl.as_raw_fd();
        let mut workers = Workers(Vec::new());
        set(true)?;
        workers.start(Call::GpuOpen, fd)?;
        workers.finish(false)?;
        workers.start(Call::Interrupt, fd)?;
        workers.finish(true)?;
        workers.start(Call::Release, fd)?;
        for _ in 0..8 {
            workers.start(Call::Ioctl, fd)?;
        }
        set(false)?;
        for _ in 0..200 {
            set(true)?;
            set(false)?;
        }
        workers.finish(false)?;
        println!("NV_RS_VM_ENTRY_GATE_PASS");
        Ok(())
    }
}

fn main() {
    std::process::exit(run());
}

#[cfg(target_arch = "x86_64")]
fn edu_virt_mode() -> Option<u32> {
    let mut mode = None;
    for leaf in (0x40000000..0x40001000).step_by(0x100) {
        let id = core::arch::x86_64::__cpuid_count(leaf, 0);
        let signature = [id.ebx, id.ecx, id.edx].map(u32::to_le_bytes);
        match signature.as_flattened() {
            b"Microsoft Hv" => return None,
            b"KVMKVMKVM\0\0\0" => mode = Some(1),
            b"TCGTCGTCGTCG" if leaf == 0x40000000 => mode = Some(0),
            _ => {}
        }
    }
    mode
}

fn run() -> i32 {
    let small_heap = match std::env::args().nth(1).as_deref() {
        Some("2") => false,
        Some("4") => true,
        _ => {
            eprintln!("NV_RS_VM_RMAPI_FAIL expected IRQ mode 2 or 4");
            return 1;
        }
    };
    #[cfg(target_arch = "x86_64")]
    let Some(virt_mode) = edu_virt_mode() else {
        eprintln!("NV_RS_VM_RMAPI_FAIL expected KVM or TCG without Hyper-V leaves");
        return 1;
    };
    #[cfg(not(target_arch = "x86_64"))]
    let virt_mode = 0;
    if let Err(err) = gate::check() {
        eprintln!("NV_RS_VM_RMAPI_FAIL entry gate: {err}");
        return 1;
    }
    let mut checks = 0;
    macro_rules! check {
        ($passed:expr) => {{
            if !$passed {
                println!(
                    "NV_RS_VM_RMAPI_FAIL line {} errno {} ({})",
                    line!(),
                    errno(),
                    stringify!($passed)
                );
                return 1;
            }
            checks += 1;
        }};
    }

    let mut block = [0u8; 16384];
    let mut list = [0u32; 201];
    let mut cards = [Card::default(); 32];
    let (mut version, mut a, mut legacy, mut c);
    let mut f;
    let (mut client, mut other, mut status) = (0, 0, 0);
    let mut words = [0u32; 96];
    let mut memblock;
    let mut strings = [[0u8; 64]; 3];
    let mut build;
    let unmapped;
    let mut dev;
    let mut wait = PollFd::default();
    let (hdev, hsub, hbin, hcc) = (0x5c000001, 0x5c000002, 0x5c000003, 0x5c000004);
    let (hnote, hbig, hvirt) = (0x5c000020, 0x5c000021, 0x5c000022);
    let mut mem = Memory::default();
    let (mut m, mut m2) = (MapMemory::default(), MapMemory::default());
    let (mut big, part, note, mut last);
    let (mut fd, fd2, mut gfd, gfd2, mut mfd, mfd2, mfd3);
    let mut registered_fd;
    let mut child = 0;
    let pid;
    let gpu;

    // Raw Linux calls deliberately include malformed requests and inaccessible
    // mappings. Typed request buffers are valid for the size passed to libc.
    unsafe {
        check!(
            size_of::<Alloc>() == 48
                && size_of::<LegacyAlloc>() == 32
                && size_of::<Control>() == 32
        );
        check!(
            size_of::<Card>() == 72
                && size_of::<Version>() == 72
                && size_of::<BuildVersion>() == 40
        );
        check!(
            size_of::<Memory>() == 128
                && size_of::<MapMemory>() == 56
                && size_of::<UnmapMemory>() == 32
        );
        fd = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(fd >= 0);

        /* NV_ESC_CHECK_VERSION_STR. */
        version = Version::default();
        version.text[..10].copy_from_slice(b"580.178.04");
        check!(ioctl_value(fd, 0xd2, &mut version) == 0 && version.reply == 1);
        version = Version::default();
        version.text[..6].copy_from_slice(b"570.00");
        check!(ioctl_value(fd, 0xd2, &mut version) == -1 && errno() == EINVAL);
        check!(c_string_matches(&version.text, b"580.178.04"));

        /* NV_ESC_SYS_PARAMS: the first value is kept. */
        memblock = 0x80000000u64;
        check!(ioctl(fd, esc(0xd6, 8), payload(&mut memblock)) == 0 && memblock == 0x80000000u64);
        check!(ioctl(fd, esc(0xd6, 8), payload(&mut memblock)) == 0);
        memblock = 0x40000000u64;
        check!(ioctl(fd, esc(0xd6, 8), payload(&mut memblock)) == -1 && errno() == EBUSY);
        check!(ioctl(fd, esc(0xd6, 4), payload(&mut memblock)) == -1 && errno() == EINVAL);

        /* NV_ESC_CARD_INFO: exactly the EDU function the test module registered. */
        cards.as_mut_ptr().write_bytes(0xa5, cards.len());
        check!(ioctl_value(fd, 0xc8, &mut cards) == 0);
        check!(cards[0].valid == 1 && cards[1].valid == 0);
        check!(cards[0].vendor == 0x1234 && cards[0].device == 0x11e8);
        check!(
            cards[0].domain == 0
                && cards[0].bus == 0
                && cards[0].slot == 1
                && cards[0].function == 0
        );
        gpu = cards[0].gpu_id;
        check!(gpu == 0x0001 && cards[0].minor == 0);
        check!(
            cards[0].reg != 0
                && cards[0].reg_size == 0x100000
                && cards[0].fb == 0
                && cards[0].fb_size == 0
        );
        for i in 0..10 {
            check!(cards[0].name[i] == 0);
        }
        check!(ioctl(fd, esc(0xc8, 71), payload(&mut cards)) == -1 && errno() == EINVAL);

        /* Client: generated handle, class rewritten to NV01_ROOT_CLIENT. */
        check!(root(fd, &mut client, &mut status) == 0 && status == 0 && client == 0xc1d00000);
        legacy = LegacyAlloc::default();
        legacy.status = SENTINEL;
        check!(
            ioctl_value(fd, 0x2b, &mut legacy) == 0
                && legacy.status == 0
                && legacy.object == 0xc1d00001
                && legacy.klass == 0x41
        );
        a = Alloc::default();
        a.root = 0x1234;
        words[0] = 0;
        a.params = words.as_mut_ptr().expose_provenance() as u64;
        check!(
            ioctl_value(fd, 0x2b, &mut a) == 0
                && a.status == 0
                && a.object == 0x1234
                && words[0] == 0x1234
        );
        a.object = 0x999;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x19 && a.object == 0x999);
        check!(ioctl(fd, esc(0x2b, 0x28), payload(&mut a)) == -1 && errno() == EINVAL);

        /* 0x101 build version (deprecated converter): three user buffers. */
        strings.fill([0xa5; 64]);
        build = BuildVersion::default();
        build.size = 0x50;
        for i in 0..3 {
            build.pointers[i] = strings[i].as_mut_ptr().expose_provenance() as u64;
        }
        check!(
            control(
                fd,
                client,
                client,
                0x101,
                payload(&mut build),
                size_of_val(&build)
            ) == Ok(0)
        );
        check!(
            c_string_matches(&strings[0], b"580.178.04")
                && c_string_matches(&strings[1], b"rel/gpu_drv/r580/r582_73-627")
        );
        check!(c_string_matches(
            &strings[2],
            b"Private r582_73 rel/gpu_drv/r580/r582_73-627 unknown"
        ));
        check!(
            strings[0][11] == 0xa5
                && build.changelist[0] == 0x024ae753
                && build.changelist[1] == 0x024ae753
        );
        build.size = 52;
        build.changelist[0] = 0;
        check!(
            control(
                fd,
                client,
                client,
                0x101,
                payload(&mut build),
                size_of_val(&build)
            ) == Ok(0x3a)
                && build.changelist[0] == 0
        );
        build.pointers[1] = 0;
        check!(
            control(
                fd,
                client,
                client,
                0x101,
                payload(&mut build),
                size_of_val(&build)
            ) == Ok(0)
                && build.size == 53
        );
        unmapped = mmap(
            null_mut(),
            4096,
            PROT_NONE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        );
        check!(unmapped != MAP_FAILED);
        build.size = 0x50;
        build.pointers[1] = unmapped.expose_provenance() as u64;
        check!(
            control(
                fd,
                client,
                client,
                0x101,
                payload(&mut build),
                size_of_val(&build)
            ) == Ok(0x1e)
        );

        /* The two share-policy requests of the workload, then the system queries. */
        words[0] = client;
        words[1] = 1;
        words[2] = 4;
        check!(control(fd, client, client, 0xd04, payload(&mut words), 12) == Ok(0));
        words[1] = 4;
        words[2] = 0x00040004;
        check!(control(fd, client, client, 0xd04, payload(&mut words), 12) == Ok(0));
        words[2] = 8;
        check!(control(fd, client, client, 0xd04, payload(&mut words), 12) == Ok(0x1f));
        // R580 reports bits 0 and 3 when the default IMEX channel count is nonzero.
        words[0] = 0xa5a5a5a5;
        check!(
            control(fd, client, client, 0x1f0, payload(&mut words), 4) == Ok(0) && words[0] == 9
        );
        words.fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, client, 0x214, payload(&mut words), 384) == Ok(0));
        check!(words[0] == gpu && words[1] == 0xffffffff && words[31] == 0xffffffff);
        check!(
            words[32] == 0xffffffff
                && words[63] == 0xffffffff
                && words[64] == 0
                && words[65] == 0xa5a5a5a5
        );
        block.fill(0xa5);
        check!(control(fd, client, client, 0xa04, payload(&mut block), 2244) == Ok(0));
        check!(block[..5] == *b"\0\0\0\0\xa5");
        words.fill(u32::from_ne_bytes([0xff; 4]));
        words[0] = gpu;
        words[32] = 0;
        check!(control(fd, client, client, 0x215, payload(&mut words), 132) == Ok(0));
        words[1] = 0x7777;
        check!(control(fd, client, client, 0x215, payload(&mut words), 132) == Ok(0x1f));
        words[0] = 0xffff;
        check!(control(fd, client, client, 0x215, payload(&mut words), 132) == Ok(0));
        block.fill(0xa5);
        check!(control(fd, client, client, 0x288, payload(&mut block), 3076) == Ok(0));
        for (word, bytes) in words.iter_mut().zip(block[..16].chunks_exact(4)) {
            *word = u32::from_ne_bytes(bytes.try_into().unwrap());
        }
        check!(
            words[0] == 1
                && words[1] == gpu
                && words[2] == 0xffffffff
                && words[3] == 0xffffffff
                && block[16] == 0xa5
        );
        /* The GPU is probed but its adapter is not initialized: it is not attached. */
        words.fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, client, 0x201, payload(&mut words), 128) == Ok(0));
        for i in 0..32 {
            check!(words[i] == 0xffffffff);
        }
        words[0] = gpu;
        words[1] = 0xa5a5a5a5;
        check!(
            control(fd, client, client, 0x205, payload(&mut words), 32) == Ok(0x1f)
                && words[1] == 0xa5a5a5a5
        );
        check!(control(fd, client, client, 0x202, payload(&mut words), 40) == Ok(0x1f));
        block.fill(0xa5);
        check!(control(fd, client, client, 0x13e, payload(&mut block), 1032) == Ok(0));
        check!(
            c_string_matches(&block, b"580.178.04")
                && c_string_matches(&block[512..], b"r582_73")
                && block[255] == 0
        );

        /* Entry checks of the control path, in the original's order. */
        check!(control(fd, 0xbad, 0xbad, 0x20800000, null_mut(), 0) == Ok(0));
        check!(control(fd, 0xbad, client, 0x214, payload(&mut words), 384) == Ok(0x23));
        check!(control(fd, client, 0xbad, 0x214, payload(&mut words), 384) == Ok(0x57));
        check!(control(fd, client, 0xbad, 0x214, payload(&mut words), 380) == Ok(0x1f));
        check!(control(fd, client, client, 0x214, null_mut(), 384) == Ok(0x1f));
        check!(control(fd, client, client, 0x2ff, payload(&mut words), 4) == Ok(0x56));
        check!(control(fd, client, client, 0x20800102, payload(&mut block), 564) == Ok(0x56));
        /* 0xd01 names an object of the client: none yet, and never the client itself. */
        words[0] = 0xbad;
        words[1] = 0;
        check!(control(fd, client, client, 0xd01, payload(&mut words), 12) == Ok(0x57));
        words[0] = client;
        check!(control(fd, client, client, 0xd01, payload(&mut words), 12) == Ok(0x31));
        words[0] = 0xa5a5a5a5;
        check!(
            control(fd, client, client, 0x27b, payload(&mut words), 4) == Ok(0) && words[0] == 0
        );
        check!(
            control(fd, client, client, 0x136, payload(&mut words), 4) == Ok(0) && words[0] == 1
        );
        check!(control(fd, client, client, 0x214, unmapped.cast(), 384) == Ok(0x1e));
        c = Control::default();
        c.client = client;
        c.object = client;
        c.cmd = 0x214;
        c.flags = 1;
        c.params = words.as_mut_ptr().expose_provenance() as u64;
        c.size = 384;
        check!(ioctl_value(fd, 0x2a, &mut c) == 0 && c.status == 0x1f);
        c.flags = 4;
        check!(ioctl_value(fd, 0x2a, &mut c) == 0 && c.status == 0x6a);
        check!(ioctl(fd, esc(0x2a, 0x1c), payload(&mut c)) == -1 && errno() == EINVAL);
        /* The XFER envelope carries the same request. */
        c.flags = 0;
        c.status = SENTINEL;
        words.fill(u32::from_ne_bytes([0xa5; 4]));
        let mut x = Transfer {
            cmd: 0x2a,
            size: size_of_val(&c) as u32,
            pointer: from_mut(&mut c).expose_provenance() as u64,
        };
        check!(ioctl_value(fd, 0xd3, &mut x) == 0 && c.status == 0 && words[0] == gpu);

        /* Objects. The GPU's device node is not open, so the GPU is not attached and a device
         * cannot be made on it; the handle is assigned first. */
        a = Alloc::default();
        a.root = client;
        a.parent = client;
        a.klass = 0x80;
        block[..56].fill(0);
        a.params = block.as_mut_ptr().expose_provenance() as u64;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x40 && a.object == 0xcaf00000);
        a.object = 0;
        a.parent = 0xdead;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x57 && a.object == 0);
        a.parent = client;
        a.klass = 0x2080;
        a.params = 0;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x36);
        a.klass = 0x12345;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x22);
        a.klass = 0xc36f;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x1f);
        a.klass = 0x80;
        a.params = unmapped.expose_provenance() as u64;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0x1e);

        /* Device node: opening it attaches the GPU (without engines). */
        check!(size_of::<Device>() == 56);
        gfd = open(GPU_NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(gfd >= 0);
        words.fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, client, 0x201, payload(&mut words), 128) == Ok(0));
        check!(words[0] == gpu && words[1] == 0xffffffff);
        words.fill(u32::from_ne_bytes([0xa5; 4]));
        words[0] = gpu;
        check!(control(fd, client, client, 0x205, payload(&mut words), 32) == Ok(0));
        check!(
            words[1] == 0
                && words[2] == 0
                && words[3] == 0
                && words[4] == 0
                && words[5] == gpu
                && words[6] == 0
                && words[7] == 0xffffffff
        );
        words.fill(u32::from_ne_bytes([0xff; 4]));
        words[0] = gpu;
        check!(control(fd, client, client, 0x216, payload(&mut words), 128) == Ok(0));
        words[0] = 0x7777;
        check!(control(fd, client, client, 0x216, payload(&mut words), 128) == Ok(0x1f));
        /* Escapes on the device node: object escapes belong to the control node. */
        check!(ioctl_value(gfd, 0x2b, &mut a) == -1 && errno() == EINVAL);
        check!(ioctl_value(gfd, 0x2a, &mut c) == -1 && errno() == EINVAL);
        check!(ioctl_value(gfd, 0xc8, &mut cards) == -1 && errno() == EINVAL);
        /* NV_ESC_REGISTER_FD: one control file per file, never itself, never a device file. */
        registered_fd = fd;
        check!(ioctl(gfd, esc(0xc9, 4), payload(&mut registered_fd)) == 0 && registered_fd == fd);
        check!(ioctl(gfd, esc(0xc9, 4), payload(&mut registered_fd)) == -1 && errno() == EINVAL);
        gfd2 = open(GPU_NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(gfd2 >= 0);
        registered_fd = gfd;
        check!(ioctl(gfd2, esc(0xc9, 4), payload(&mut registered_fd)) == -1 && errno() == EINVAL);
        registered_fd = 9999;
        check!(ioctl(gfd2, esc(0xc9, 4), payload(&mut registered_fd)) == -1 && errno() == EINVAL);
        registered_fd = fd;
        check!(ioctl(gfd2, esc(0xc9, 8), payload(&mut memblock)) == -1 && errno() == EINVAL);
        check!(ioctl(gfd2, esc(0xc9, 4), payload(&mut registered_fd)) == 0);
        check!(ioctl(fd, esc(0xc9, 4), payload(&mut registered_fd)) == -1 && errno() == EINVAL);
        /* mmap and poll exist; nothing can be mapped and no event can be pending yet. */
        check!(
            mmap(null_mut(), 4096, PROT_READ, MAP_SHARED, gfd, 0) == MAP_FAILED
                && errno() == EINVAL
        );
        check!(
            mmap(null_mut(), 4096, PROT_READ, MAP_SHARED, fd, 0) == MAP_FAILED && errno() == EINVAL
        );
        wait.fd = gfd;
        wait.events = POLLIN | POLLPRI;
        wait.revents = 0;
        check!(poll(&mut wait, 1, 0) == 0 && wait.revents == 0);
        /* Device: the workload's parameters; rules of the original's constructor. */
        dev = Device::default();
        dev.share = client;
        dev.mode = 2;
        dev.device = 1;
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x22);
        dev.device = 32;
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x1f);
        dev.device = 0;
        dev.share = 0x12345;
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x33);
        dev.share = client;
        dev.flags = 8;
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x1f);
        dev.flags = 0;
        check!(make(fd, client, client, hdev, 0x80, null_mut()) == 0x1f);
        /* A process that does not hold the device node open is refused. */
        pid = fork();
        check!(pid >= 0);
        if pid == 0 {
            close(gfd);
            close(gfd2);
            _exit(
                if make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x1b {
                    0
                } else {
                    1
                },
            );
        }
        check!(waitpid(pid, &mut child, 0) == pid && child == 0);
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0);
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x19);
        words[0] = 8;
        check!(make(fd, client, hdev, hsub, 0x2080, payload(&mut words)) == 0x22);
        words[0] = 0;
        check!(make(fd, client, hdev, hsub, 0x2080, payload(&mut words)) == 0);
        check!(make(fd, client, hdev, 0, 0x2080, payload(&mut words)) == 0x1a);
        check!(make(fd, client, hdev, hbin, 0x2081, null_mut()) == 0x36);
        check!(make(fd, client, hsub, hbin, 0x2081, null_mut()) == 0);
        check!(make(fd, client, client, hcc, 0xcb33, null_mut()) == 0);
        /* A class without a constructor: GK110_SUBDEVICE_GRAPHICS (0xa0e0) is Kepler-only, so
         * the original refuses it here too (unsupported class -> NOT_SUPPORTED, 0x56). */
        check!(make(fd, client, hsub, 0, 0xa0e0, null_mut()) == 0x56);
        check!(make(fd, client, hsub, 0x5c000027, 0x90e7, null_mut()) == 0);
        check!(make(fd, client, hsub, 0x5c000028, 0xc361, null_mut()) == 0);
        check!(
            make(fd, client, hsub, 0x5c000029, 0x90e6, null_mut()) == 0
                && make(fd, client, hsub, 0x5c00002a, 0x9096, null_mut()) == 0
        );
        words[..4].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, 0x5c000029, 0x90e60101, payload(&mut words), 16) == Ok(0));
        check!(
            words[0] == 0x100
                && words[1] == 0x02003000
                && words[2] == 0x02003000
                && words[3] == 0x00400000
        );
        words[0] = 0x5c000028;
        words[1] = 0;
        words[2] = 0xa5a5a5a5;
        check!(
            control(fd, client, client, 0xd01, payload(&mut words), 12) == Ok(0) && words[2] == 3
        );
        /* Slice 6, channel classes. This node has no engine side, so after their parameter
         * checks they are unavailable (0x56) and nothing is constructed. */
        {
            let mut tsg = [0u32, 0, 0, 1, 0];
            let mut share = [0u32, 1, 0];
            let mut engine = [0u32; 4];
            let mut chan = [0u32; 92];
            let mut ev = OsEvent {
                client,
                device: hsub,
                fd: gfd as u32,
                status: SENTINEL,
            };
            let mut evp = Event::default();
            let mut listing = ChannelList {
                handles: words.as_mut_ptr().expose_provenance() as u64,
                ids: words.as_mut_ptr().expose_provenance() as u64,
                ..ChannelList::default()
            };
            let (htsg, hev) = (0x5c000030, 0x5c000040);
            check!(
                size_of_val(&chan) == 368
                    && size_of_val(&evp) == 24
                    && size_of_val(&ev) == 16
                    && size_of_val(&listing) == 24
            );
            check!(make(fd, client, hdev, htsg, 0xa06c, payload(&mut tsg)) == 0x56);
            tsg[3] = 2;
            check!(make(fd, client, hdev, htsg, 0xa06c, payload(&mut tsg)) == 0x1f);
            /* A handle of another class as the address space: 0x33 in the original's record
             * (target/rmapi/original-rmapi-channel.txt, case chan-group). */
            tsg[3] = 1;
            tsg[2] = hsub;
            check!(make(fd, client, hdev, htsg, 0xa06c, payload(&mut tsg)) == 0x33);
            tsg[2] = 0;
            check!(make(fd, client, hsub, htsg, 0xa06c, payload(&mut tsg)) == 0x36);
            check!(make(fd, client, hdev, htsg, 0xa06c, null_mut()) == 0x1f);
            check!(make(fd, client, hdev, htsg + 1, 0x9067, payload(&mut share)) == 0x36);
            /* Failed allocations do not copy out parameters (cid at +0x84 stays 0). */
            check!(
                make(fd, client, hdev, htsg + 2, 0xc36f, payload(&mut chan)) == 0x56
                    && chan[33] == 0
            );
            check!(
                make(fd, client, hdev, htsg + 2, 0xc36f, payload(&mut chan)) == 0x56
                    && chan[33] == 0
            );
            chan[5] = 1;
            check!(
                make(fd, client, hdev, htsg + 2, 0xc36f, payload(&mut chan)) == 0x56
                    && chan[33] == 0
            );
            chan[5] = 0;
            chan[6] = 1;
            chan[7] = 1;
            check!(
                make(fd, client, hdev, htsg + 2, 0xc36f, payload(&mut chan)) == 0x1f
                    && chan[33] == 0
            );
            check!(make(fd, client, hdev, htsg + 3, 0xc3c0, payload(&mut engine)) == 0x36);
            check!(make(fd, client, hdev, htsg + 3, 0xc3b5, payload(&mut engine)) == 0x36);
            /* Controls that read channel state: no channel can exist. */
            check!(control(fd, client, hdev, 0x80170d, payload(&mut listing), 24) == Ok(0x1f));
            words[0] = 0x1234;
            words[1] = 0x5678;
            listing.count = 1;
            listing.handles = words.as_mut_ptr().expose_provenance() as u64;
            listing.ids = (&raw mut words[1]).expose_provenance() as u64;
            check!(
                control(fd, client, 0xbad, 0x80170d, payload(&mut listing), 24) == Ok(0x57)
                    && words[1] == 0x5678
                    && control(fd, client, hdev, 0x80170d, payload(&mut listing), 24) == Ok(0)
                    && words[1] == 0xffffffff
            );
            words[0] = 0x1234;
            words[1] = 0;
            words[2] = 0;
            words[3] = 0;
            check!(control(fd, client, hsub, 0x20801218, payload(&mut words), 16) == Ok(0x57));
            check!(control(fd, client, hdev, 0xa06c0101, payload(&mut words), 3) == Ok(0x56));
            /* OS events and event objects through the device file that registered `fd`. */
            check!(ioctl_value(gfd, 0xce, &mut ev) == 0 && ev.status == 0);
            ev.status = SENTINEL;
            check!(ioctl_value(gfd, 0xce, &mut ev) == 0 && ev.status == 0x1a);
            check!(ioctl(gfd, esc(0xce, 12), payload(&mut ev)) == -1 && errno() == EINVAL);
            evp.parent = client;
            evp.source = 0;
            evp.klass = 0x79;
            evp.index = 0x3800000c;
            evp.data = gfd as u64;
            check!(
                make(gfd, client, hsub, hev, 0x79, payload(&mut evp)) == 0 && evp.source == hsub
            );
            check!(evp.data != 0 && evp.data != gfd as u64 && evp.index == 0x3800000c);
            evp.data = 9999;
            evp.source = 0;
            check!(
                make(gfd, client, hsub, hev + 1, 0x79, payload(&mut evp)) == 0x57
                    && evp.source == hsub
                    && evp.data == 9999
            );
            evp.data = gfd as u64;
            evp.index = 0x38000001;
            check!(make(gfd, client, hsub, hev + 1, 0x79, payload(&mut evp)) == 0x56);
            evp.data = gfd as u64;
            evp.index = 0x3000000c;
            check!(
                make(gfd, client, hdev, hev + 1, 0x79, payload(&mut evp)) == 0x31
                    && evp.source == hdev
            );
            /* Class 0x05 names the class in its parameters; the control node takes it too. */
            evp.data = gfd as u64;
            evp.index = 0x38000019;
            check!(
                make(fd, client, hsub, hev + 1, 0x05, payload(&mut evp)) == 0
                    && evp.data != gfd as u64
            );
            wait.fd = gfd;
            wait.events = POLLIN | POLLPRI;
            wait.revents = 0;
            check!(poll(&mut wait, 1, 0) == 0 && wait.revents == 0);
            ev.status = SENTINEL;
            check!(ioctl_value(gfd, 0xcf, &mut ev) == 0 && ev.status == 0);
            ev.status = SENTINEL;
            check!(ioctl_value(gfd, 0xcf, &mut ev) == 0 && ev.status == 0x28);
            evp.data = gfd as u64;
            evp.index = 0x3800000c;
            check!(make(gfd, client, hsub, hev + 2, 0x79, payload(&mut evp)) == 0x57);
            f = Free {
                root: client,
                parent: 0,
                object: hev,
                status: SENTINEL,
            };
            check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
            /* The other event and a second OS event record are left for the close paths. */
            ev.fd = 77;
            ev.status = SENTINEL;
            check!(ioctl_value(gfd, 0xce, &mut ev) == 0 && ev.status == 0);
        }
        /* Information controls that need no engine state. */
        block[..8].fill(0xa5);
        check!(
            control(fd, client, hcc, 0xcb330101, payload(&mut block), 6) == Ok(0)
                && block[..7] == *b"\0\0\0\0\0\0\xa5"
        );
        words[0] = 0xa5a5a5a5;
        check!(
            control(fd, client, hdev, 0x800280, payload(&mut words), 4) == Ok(0) && words[0] == 1
        );
        words[..2].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(
            control(fd, client, hdev, 0x800289, payload(&mut words), 8) == Ok(0)
                && words[0] == virt_mode
                && words[1] == 0xa5a5a500
        );
        words[..4].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, hsub, 0x20801701, payload(&mut words), 16) == Ok(0));
        check!(words[0] == 0x140 && words[1] == 0 && words[2] == 0xa1 && words[3] == 0);
        words[..4].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, hsub, 0x20801801, payload(&mut words), 16) == Ok(0));
        check!(words[0] == 0x11e81234 && words[3] == 0x11e8 && words[2] < 0x100);
        words[0] = 0xa5a5a5a5;
        check!(
            control(fd, client, hsub, 0x20800119, payload(&mut words), 4) == Ok(0) && words[0] == 0
        );
        words[0] = 0xa5a5a5a5;
        check!(
            control(fd, client, hsub, 0x20800131, payload(&mut words), 4) == Ok(0) && words[0] == 0
        );
        check!(control(fd, client, hsub, 0x20800146, null_mut(), 0) == Ok(0x63));
        check!(control(fd, client, hsub, 0x20800145, null_mut(), 0) == Ok(0));
        check!(control(fd, client, hsub, 0x20800146, null_mut(), 0) == Ok(0));
        words[..83].fill(u32::from_ne_bytes([0xa5; 4]));
        words[0] = 2;
        words[1] = 0;
        words[3] = 0x28;
        check!(control(fd, client, hsub, 0x20808159, payload(&mut words), 332) == Ok(0));
        check!(words[2] == 0 && words[4] == 0 && words[5] == 0xa5a5a5a5);
        words[3] = 0x29;
        words[4] = 0xa5a5a5a5;
        check!(
            control(fd, client, hsub, 0x20808159, payload(&mut words), 332) == Ok(0x1f)
                && words[4] == 0xa5a5a5a5
        );
        block[0] = 0xa5;
        check!(
            control(fd, client, hsub, 0x20808162, payload(&mut block), 1) == Ok(0) && block[0] == 0
        );
        block[..72].fill(0xa5);
        check!(control(fd, client, hsub, 0x20803601, payload(&mut block), 72) == Ok(0));
        for i in 0..72 {
            check!(block[i] == 0);
        }
        block[..28].fill(0xa5);
        check!(control(fd, client, hsub, 0x2080182b, payload(&mut block), 28) == Ok(0));
        for i in 0..28 {
            check!(block[i] == 0);
        }
        block[..992].fill(0xa5);
        check!(control(fd, client, hbin, 0x20810108, payload(&mut block), 992) == Ok(0));
        check!(
            block[0] == 0
                && block[1] == 0xa5
                && block[0x84] == 0
                && block[0x87] == 0
                && block[0x88] == 0xa5
                && block[0x3d8] == 0
        );
        // The EDU GV100 lacks display hardware and virtual heads. The sweep removes
        // nine display classes and GRID_DISPLAYLESS (0xa083) from the 108 classes.
        list.fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, hdev, 0x800292, payload(&mut list), 804) == Ok(0));
        check!(list[0] == 98 && list[1] == 0xf && list[98] == 0xc361 && list[99] == 0xa5a5a5a5);
        check!(list[1..=98]
            .iter()
            .all(|&class| !matches!(class, 0x73 | 0xa083) && class & 0xfff0 != 0xc370));
        check!(control(fd, client, hsub, 0x800292, payload(&mut list), 804) == Ok(0x56));
        /* Host capabilities (no NVIDIA host bridge), PCIe atomics words, RC watchdog requests. */
        block[..4].fill(0xa5);
        check!(
            control(fd, client, hdev, 0x801402, payload(&mut block), 3) == Ok(0)
                && block[..4] == *b"\0\0\0\xa5"
        );
        block[..112].fill(0);
        check!(control(fd, client, hsub, 0x2080182a, payload(&mut block), 112) == Ok(0));
        block[0] = 1;
        check!(control(fd, client, hsub, 0x2080182a, payload(&mut block), 112) == Ok(0x56));
        check!(control(fd, client, hsub, 0x20802210, null_mut(), 0) == Ok(0));
        check!(control(fd, client, hsub, 0x20802210, null_mut(), 0) == Ok(0));
        check!(control(fd, client, hsub, 0x2080220c, null_mut(), 0) == Ok(0));
        check!(control(fd, client, hdev, 0x20802210, null_mut(), 0) == Ok(0x56));
        /* Slice 3c. The engine list behind the copy-engine class update: with the fixture's
         * PCE-LCE words the ninth copy engine is stubbed (15 engines, COPY8 = 0x11 absent). */
        list.fill(u32::from_ne_bytes([0xa5; 4]));
        check!(control(fd, client, hsub, 0x20800170, payload(&mut list), 340) == Ok(0));
        check!(
            list[0] == 15
                && list[1] == 1
                && list[2] == 9
                && list[9] == 0x10
                && list[10] == 0x13
                && list[15] == 0x26
                && list[16] == 0xa5a5a5a5
        );
        check!(control(fd, client, hdev, 0x20800170, payload(&mut list), 340) == Ok(0x56));
        /* Slice 4. The two address spaces of the workload: externally owned with page faulting
         * at 0x1000, and RM-managed at 0x5000000. */
        list[..14].fill(u32::from_ne_bytes([0; 4]));
        list[1] = 0x48;
        list[10] = 0x1000;
        check!(make(fd, client, hdev, 0x5c000010, 0x90f1, payload(&mut list)) == 0);
        check!(
            list[2] == 0xfffff000 && list[3] == 0x1ffff && list[10] == 0x1000 && list[1] == 0x48
        );
        list[..14].fill(u32::from_ne_bytes([0; 4]));
        list[10] = 0x5000000;
        check!(
            make(fd, client, hdev, 0x5c000011, 0x90f1, payload(&mut list)) == 0
                && list[2] == 0xfb000000
                && list[3] == 0x1ffff
        );
        list[..14].fill(u32::from_ne_bytes([0; 4]));
        list[1] = 0x40;
        check!(make(fd, client, hdev, 0x5c000013, 0x90f1, payload(&mut list)) == 0x1f);
        list[..14].fill(u32::from_ne_bytes([0; 4]));
        list[0] = 3;
        check!(make(fd, client, hdev, 0x5c000013, 0x90f1, payload(&mut list)) == 0x40);
        check!(make(fd, client, client, 0x5c000013, 0x90f1, payload(&mut list)) == 0x36);
        list[..48].fill(u32::from_ne_bytes([0xa5; 4]));
        list[41] = 0x5c000010;
        check!(control(fd, client, hdev, 0x801806, payload(&mut list), 192) == Ok(0));
        check!(
            list[0] == 49
                && list[3] == 0x10000
                && list[4] == 0x10000
                && list[7] == 0x100
                && list[11] == 0xa5a5a5a5
                && list[42] == 0x1000
                && list[43] == 0
                && list[46] == 0x211000
        );
        list[41] = 0;
        check!(control(fd, client, hdev, 0x801806, payload(&mut list), 192) == Ok(0x40));
        list[41] = hsub;
        check!(control(fd, client, hdev, 0x801806, payload(&mut list), 192) == Ok(0x33));
        /* ThirdPartyP2P and its VA-space registration; the object is invalidated when a
         * registered space goes away. */
        words[0] = 1;
        check!(make(fd, client, hsub, 0x5c000012, 0x503c, payload(&mut words)) == 0);
        check!(make(fd, client, hsub, 0x5c000013, 0x503c, payload(&mut words)) == 0x63);
        words[..4].fill(u32::from_ne_bytes([0xa5; 4]));
        words[0] = 0x5c000010;
        check!(control(fd, client, 0x5c000012, 0x503c0102, payload(&mut words), 16) == Ok(0));
        check!(words[1] == 0xa5a5a5a5 && words[2] == 0xfe00 && words[3] == 0);
        check!(control(fd, client, 0x5c000012, 0x503c0102, payload(&mut words), 16) == Ok(0x19));
        f.root = client;
        f.parent = 0;
        f.object = 0x5c000010;
        f.status = SENTINEL;
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        words[0] = 0x5c000011;
        check!(control(fd, client, 0x5c000012, 0x503c0102, payload(&mut words), 16) == Ok(0x6e));
        f.object = 0x5c000012;
        f.status = SENTINEL;
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        check!(control(fd, client, 0x5c000012, 0x503c0102, payload(&mut words), 16) == Ok(0x57));
        /* Control cache: the stored reply of 0x20801701 answers on the device handle, where its
         * handler is not exported; an object without a GPU attribute takes the normal path. */
        words[..4].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(
            control(fd, client, hdev, 0x20801701, payload(&mut words), 16) == Ok(0)
                && words[0] == 0x140
                && words[2] == 0xa1
        );
        words[..4].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(
            control(fd, client, hbin, 0x20801701, payload(&mut words), 16) == Ok(0x56)
                && words[0] == 0xa5a5a5a5
        );
        check!(control(fd, client, hsub, 0x20801701, payload(&mut words), 12) == Ok(0x1f));
        /* Priority 2B information controls. */
        block[..564].fill(0);
        block[0] = 1;
        // TESLA_GRID_VWS_CAPABILITY is false for this unbranded EDU fixture.
        block[4] = 0x11;
        block[8..12].fill(0xa5);
        check!(
            control(fd, client, hsub, 0x20800102, payload(&mut block), 564) == Ok(0)
                && block[8..12] == [0; 4]
        );
        block[..420].fill(0);
        block[0] = 1;
        block[4] = 0;
        check!(
            control(fd, client, hsub, 0x20801823, payload(&mut block), 420) == Ok(0)
                && block[8] == 3
        );
        block[..48].fill(0);
        check!(
            control(fd, client, hsub, 0x20801227, payload(&mut block), 48) == Ok(0)
                && block[0] == 0xb0
                && block[0x28] == 1
        );
        block[..9240].fill(0);
        check!(
            control(fd, client, hsub, 0x2080121b, payload(&mut block), 9240) == Ok(0)
                && block[0x2400] == 80
                && block[0x2402] == 40
        );
        {
            let mut gr_list = [0x0cu32, 0, 0x08, 0, 0, 0];
            let mut gri = GraphicsInfo {
                count: 3,
                ptr: gr_list.as_mut_ptr().expose_provenance() as u64,
                ..GraphicsInfo::default()
            };
            check!(
                control(fd, client, hsub, 0x20801201, payload(&mut gri), 32) == Ok(0)
                    && gr_list[1] == 0x700
                    && gr_list[3] == 80
                    && gr_list[5] == 1 // MAXCLIPS on a non-Quadro board
            );
        }
        block[..3].fill(0xa5);
        check!(
            control(fd, client, hdev, 0x801307, payload(&mut block), 3) == Ok(0)
                && block[0] == 0x0b
                && block[1] == 0x01
                && block[2] == 0x12
        );
        words[..50].fill(u32::from_ne_bytes([0xa5; 4]));
        check!(
            control(fd, client, hsub, 0x20801803, payload(&mut words), 200) == Ok(0)
                && words[0] == 4
        );
        block[..132].fill(0);
        check!(
            control(fd, client, hsub, 0x20800110, payload(&mut block), 132) == Ok(0)
                && block[4] != 0
        );
        block[..64].fill(0);
        check!(
            control(fd, client, hsub, 0x20800111, payload(&mut block), 64) == Ok(0)
                && c_string_matches(&block, b"GV100GL-A")
        );
        words[..6].fill(u32::from_ne_bytes([0; 4]));
        check!(
            control(fd, client, hsub, 0x2080122a, payload(&mut words), 24) == Ok(0)
                && words[4] == 0x3f
        );
        words[..6].fill(u32::from_ne_bytes([0; 4]));
        words[4] = 3;
        check!(
            control(fd, client, hsub, 0x2080122b, payload(&mut words), 24) == Ok(0)
                && words[5] == 0x7e
        );
        block[..1928].fill(0);
        block[0] = 1;
        block[8] = 2;
        block[16] = 3;
        check!(
            control(fd, client, hsub, 0x20803801, payload(&mut block), 1928) == Ok(0)
                && block[12] == 0
                && block[20] == 3
        );
        /* A subdevice command that is not cacheable is not exported by the device. */
        check!(control(fd, client, hdev, 0x20800131, payload(&mut words), 4) == Ok(0x56));
        /* Slice 5. Memory objects. System memory (0x3e) with the workload's parameters: a
         * 4 KiB notifier (type 13, which also gets a kernel mapping) and 2 MiB. */
        check!(sysmem(fd, client, hdev, hnote, hdev, 13, 0x1000, &mut mem) == 0);
        check!(
            mem.attr == 0x2a800000
                && mem.attr2 == 9
                && mem.alignment == 0x1000
                && mem.size == 0x1000
                && mem.offset == 0
                && mem.limit == 0xfff
        );
        check!(sysmem(fd, client, hdev, hbig, client, 0, 0x200000, &mut mem) == 0);
        check!(
            mem.attr == 0x2a800000
                && mem.attr2 == 9
                && mem.alignment == 0x1000
                && mem.size == 0x200000
                && mem.offset == 0
                && mem.limit == 0x1fffff
        );
        words[0] = hbig;
        words[1] = 0;
        words[2] = 0xa5a5a5a5;
        check!(
            control(fd, client, client, 0xd01, payload(&mut words), 12) == Ok(0) && words[2] == 1
        );
        /* The node's page budget is 256 MiB: three more objects of 64 MiB fit, a fourth does not. */
        for i in 0..3 {
            check!(
                sysmem(
                    fd,
                    client,
                    hdev,
                    0x5c000030 + i,
                    client,
                    0,
                    0x4000000,
                    &mut mem
                ) == 0
                    && mem.limit == 0x3ffffff
            );
        }
        check!(sysmem(fd, client, hdev, 0x5c000033, client, 0, 0x4000000, &mut mem) == 0x51);
        for i in 0..3 {
            f.root = client;
            f.parent = 0;
            f.object = 0x5c000030 + i;
            f.status = SENTINEL;
            check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        }
        check!(sysmem(fd, client, hdev, 0x5c000033, client, 0, 0x4000000, &mut mem) == 0);
        f.object = 0x5c000033;
        f.status = SENTINEL;
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        /* NV_ESC_RM_MAP_MEMORY: the mapping context goes to a control file of this driver. */
        mfd = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        mfd2 = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        mfd3 = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(mfd >= 0 && mfd2 >= 0 && mfd3 >= 0);
        check!(map(fd, client, hdev, hbig, 0, 0x200000, 9999, &mut m) == 0x1f);
        check!(map(fd, client, hdev, hbig, 0, 0x200000, gfd, &mut m) == 0x1f);
        check!(map(fd, client, hdev, hbig, 0, 0x200000, 0, &mut m) == 0x1f);
        check!(map(fd, client, hdev, hbig, 0x200000, 0x1000, mfd, &mut m) == 0x20);
        check!(map(fd, client, hdev, hbig, 0x1ff000, 0x2000, mfd, &mut m) == 0x2e);
        /* None of the refused requests left a context behind. */
        check!(
            mmap(null_mut(), 4096, PROT_READ, MAP_SHARED, mfd, 0) == MAP_FAILED
                && errno() == EINVAL
        );
        check!(map(fd, client, hdev, hbig, 0, 0x200000, mfd, &mut m) == 0);
        check!(m.address != 0 && (m.address & 0xfff) == 0 && m.flags == 0x03008000);
        /* One context per file, for the life of the file. */
        check!(map(fd, client, hdev, hbig, 0, 0x1000, mfd, &mut m2) == 0x63);
        check!(map(fd, client, hdev, hnote, 0, 0x1000, mfd, &mut m2) == 0x63);
        /* mmap: offset 0 only, inside the allocation, shared. */
        check!(
            mmap(
                null_mut(),
                4096,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                mfd,
                4096
            ) == MAP_FAILED
                && errno() == EINVAL
        );
        check!(
            mmap(
                null_mut(),
                0x201000,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                mfd,
                0
            ) == MAP_FAILED
                && errno() == ERANGE
        );
        check!(
            mmap(
                null_mut(),
                4096,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE,
                mfd,
                0
            ) == MAP_FAILED
                && errno() == EINVAL
        );
        big = mmap(
            null_mut(),
            0x200000,
            PROT_READ | PROT_WRITE,
            MAP_SHARED,
            mfd,
            0,
        );
        check!(big != MAP_FAILED);
        check!((0..0x200000)
            .step_by(0x400)
            .all(|offset| big.add(offset).read_volatile() == 0));
        for i in 0..512 {
            big.add(i * 4096 + i).write_volatile(pattern(i));
        }
        {
            use std::io::Write;
            let control = open(batch::MODE.as_ptr(), O_CLOEXEC);
            let capable = control >= 0;
            check!(capable || errno() == ENOENT);
            check!(!capable || close(control) == 0);
            if capable {
                check!(batch::benchmark(mfd));
                check!(batch::partial_failure(mfd));
            }
            println!("NV_RS_VM_PAGE_BATCH_USER_MODE {}", u8::from(capable));
            check!(std::io::stdout().flush().is_ok());
        }
        /* A second mapping of the same object, from its fourth page, with an offset in the page;
         * the address comes back with that offset. */
        check!(map(fd, client, hdev, hbig, 0x3234, 0x2000, mfd2, &mut m2) == 0);
        check!((m2.address & 0xfff) == 0x234 && m2.address != m.address);
        check!(
            mmap(null_mut(), 510 * 4096, PROT_READ, MAP_SHARED, mfd2, 0) == MAP_FAILED
                && errno() == ERANGE
        );
        part = mmap(
            null_mut(),
            0x3000,
            PROT_READ | PROT_WRITE,
            MAP_SHARED,
            mfd2,
            0,
        );
        check!(part != MAP_FAILED);
        check!(close(mfd2) == 0);
        for i in 0..3 {
            check!(part.add(i * 4096 + 3 + i).read_volatile() == pattern(3 + i));
        }
        part.add(0x234).write_volatile(0x77);
        check!(big.add(0x3234).read_volatile() == 0x77);
        /* The context can be mapped again; a shorter mapping starts at the same page. */
        last = mmap(null_mut(), 4096, PROT_READ, MAP_SHARED, mfd, 0);
        check!(
            last != MAP_FAILED
                && last.add(0).read_volatile() == pattern(0)
                && munmap(last, 4096) == 0
        );
        /* The notifier object. */
        check!(
            map(fd, client, hsub, hnote, 0, 0x1000, mfd3, &mut m2) == 0
                && (m2.address & 0xfff) == 0
        );
        check!(
            mmap(
                null_mut(),
                0x2000,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                mfd3,
                0
            ) == MAP_FAILED
                && errno() == ERANGE
        );
        note = mmap(
            null_mut(),
            0x1000,
            PROT_READ | PROT_WRITE,
            MAP_SHARED,
            mfd3,
            0,
        );
        check!(note != MAP_FAILED && note.add(5).read_volatile() == 0);
        check!(close(mfd3) == 0);
        note.add(5).write_volatile(0x5a);
        /* NV_ESC_RM_UNMAP_MEMORY names the mapping by its address; the process's own mapping
         * is not touched. */
        check!(unmap(fd, client, hdev, hbig, m.address + 0x1000) == 0x57);
        check!(unmap(fd, client, hdev, hbig, m.address) == 0);
        check!(unmap(fd, client, hdev, hbig, m.address) == 0x57);
        check!(big.add(511 * 4096 + 511).read_volatile() == pattern(511));
        /* Free with live mappings: the pages stay while they are mapped. */
        f.root = client;
        f.parent = 0;
        f.object = hbig;
        f.status = SENTINEL;
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        check!(map(fd, client, hdev, hbig, 0, 0x1000, mfd3, &mut m2) == 0x57);
        check!(
            big.add(100 * 4096 + 100).read_volatile() == pattern(100)
                && part.add(0x234).read_volatile() == 0x77
        );
        big.add(7).write_volatile(0x42);
        /* The file still carries its context of the freed object. */
        last = mmap(null_mut(), 4096, PROT_READ, MAP_SHARED, mfd, 0);
        check!(
            last != MAP_FAILED && last.add(7).read_volatile() == 0x42 && munmap(last, 4096) == 0
        );
        check!(munmap(big, 0x200000) == 0 && close(mfd) == 0);
        check!(part.add(4096 + 4).read_volatile() == pattern(4));
        /* Virtual memory (0x50a0) in the RM-managed address space, the workload's request. */
        mem = Memory::default();
        mem.owner = client;
        mem.flags = 0x8c415;
        mem.size = 0xfb000000;
        mem.offset = 0x5000000;
        mem.space = 0x5c000011;
        check!(make(fd, client, hdev, hvirt, 0x50a0, payload(&mut mem)) == 0);
        check!(
            mem.attr == 0x16000000
                && mem.attr2 == 0x100005
                && mem.range_lo == 0x5000000
                && mem.range_hi == 0xffffffff
        );
        check!(
            mem.size == 0xfb000000
                && mem.alignment == 0x200000
                && mem.offset == 0x5000000
                && mem.limit == 0xfaffffff
        );
        mem = Memory::default();
        mem.owner = client;
        mem.flags = 0x8c415;
        mem.size = 0xfb000000;
        mem.offset = 0x5000000;
        mem.space = 0x5c000011;
        check!(make(fd, client, hdev, 0x5c000023, 0x50a0, payload(&mut mem)) == 0x1a);
        words[0] = hvirt;
        words[1] = 0;
        words[2] = 0xa5a5a5a5;
        check!(control(fd, client, client, 0xd01, payload(&mut words), 12) == Ok(0x1f));
        check!(map(fd, client, hdev, hvirt, 0, 0x1000, mfd3, &mut m2) == 0x56);
        if small_heap {
            // INTx has a 64 KiB video heap. The spill consumes the full 1 MiB GTT budget.
            const SPILL: u32 = 0x5c000024;
            const SIZE: usize = 1 << 20;
            let request = Memory {
                owner: client,
                size: SIZE as u64,
                ..Memory::default()
            };
            mem = request;
            check!(make(fd, client, hdev, SPILL, 0x40, payload(&mut mem)) == 0);
            check!(map(fd, client, hdev, SPILL, 0, request.size, fd, &mut m) == 0x1f);

            // A one-page, read-only grant cannot be widened or made writable.
            mfd = open(GPU_NODE.as_ptr(), O_RDWR | O_CLOEXEC);
            check!(mfd >= 0);
            check!(map_flags(fd, client, hdev, SPILL, 4096, 4096, mfd, &mut m, 1) == 0);
            check!(
                mmap(null_mut(), 8192, PROT_READ, MAP_SHARED, mfd, 0) == MAP_FAILED
                    && errno() == ERANGE
            );
            big = mmap(null_mut(), 4096, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);
            check!(big != MAP_FAILED && big.read_volatile() == 0);
            check!(mprotect(big, 4096, PROT_READ | PROT_WRITE) == -1 && errno() == EACCES);
            check!(munmap(big, 4096) == 0 && close(mfd) == 0);
            check!(unmap(fd, client, hdev, SPILL, m.address) == 0);

            // The VMA retains the charge and data after the RM handle is freed.
            mfd = open(GPU_NODE.as_ptr(), O_RDWR | O_CLOEXEC);
            check!(mfd >= 0);
            check!(map(fd, client, hdev, SPILL, 0, request.size, mfd, &mut m) == 0);
            big = mmap(null_mut(), SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, mfd, 0);
            check!(big != MAP_FAILED && close(mfd) == 0);
            big.add(SIZE - 1).write_volatile(0x73);
            check!(unmap(fd, client, hdev, SPILL, m.address) == 0);
            f = Free {
                root: client,
                object: SPILL,
                status: SENTINEL,
                ..Free::default()
            };
            check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
            mem = request;
            check!(make(fd, client, hdev, SPILL, 0x40, payload(&mut mem)) == 0x51);
            check!(big.add(SIZE - 1).read_volatile() == 0x73 && munmap(big, SIZE) == 0);
            mem = request;
            check!(make(fd, client, hdev, SPILL, 0x40, payload(&mut mem)) == 0);
        } else {
            // MSI has no framebuffer heap. Spill must not mask NOT_SUPPORTED.
            mem = Memory::default();
            mem.owner = client;
            mem.flags = 0x1c101;
            mem.attr = 0x18000000;
            mem.size = 0x280000;
            mem.alignment = 0x200000;
            check!(make(fd, client, hdev, 0x5c000024, 0x40, payload(&mut mem)) == 0x56);
        }
        /* The last close of the device node detaches the GPU and frees its devices, and with
         * them the notifier object; its mapping stays readable. */
        check!(close(gfd2) == 0);
        check!(control(fd, client, hsub, 0x20800131, payload(&mut words), 4) == Ok(0));
        check!(close(gfd) == 0);
        check!(note.add(5).read_volatile() == 0x5a);
        words[0] = hnote;
        words[1] = 0;
        check!(control(fd, client, client, 0xd01, payload(&mut words), 12) == Ok(0x57));
        check!(control(fd, client, hsub, 0x20800131, payload(&mut words), 4) == Ok(0x57));
        check!(control(fd, client, hcc, 0xcb330101, payload(&mut block), 6) == Ok(0));
        words.fill(u32::from_ne_bytes([0xa5; 4]));
        check!(
            control(fd, client, client, 0x201, payload(&mut words), 128) == Ok(0)
                && words[0] == 0xffffffff
        );
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0x40);

        /* A second file: clients belong to the file that allocated them. */
        fd2 = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(fd2 >= 0);
        check!(control(fd2, client, client, 0x1f0, payload(&mut words), 4) == Ok(0x23));
        f = Free::default();
        f.root = client;
        f.object = client;
        f.status = SENTINEL;
        check!(ioctl_value(fd2, 0x29, &mut f) == 0 && f.status == 0x23);
        check!(root(fd2, &mut other, &mut status) == 0 && status == 0 && other == 0xc1d00002);
        words[0] = other;
        words[1] = 1;
        words[2] = 3;
        check!(control(fd, client, client, 0xd04, payload(&mut words), 12) == Ok(0));
        check!(close(fd2) == 0);
        check!(control(fd, client, client, 0xd04, payload(&mut words), 12) == Ok(0x33));

        /* Free: a handle that names nothing succeeds; the parent field is ignored. */
        f.root = client;
        f.parent = 0xdeadbeef;
        f.object = 0x5c000002;
        f.status = SENTINEL;
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        f.object = client;
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0);
        check!(ioctl_value(fd, 0x29, &mut f) == 0 && f.status == 0x33);
        check!(control(fd, client, client, 0x1f0, payload(&mut words), 4) == Ok(0x23));
        check!(root(fd, &mut other, &mut status) == 0 && status == 0 && other == 0xc1d00003);

        /* Escapes outside the slice. */
        block.fill(0);
        check!(ioctl(fd, esc(0x2c, 0x20), payload(&mut block)) == -1 && errno() == EINVAL);
        check!(ioctl(fd, esc(0x4e, 0x38), payload(&mut block)) == 0 && block[40] == 0x23);
        check!(ioctl(fd, esc(0x27, 0x38), payload(&mut block)) == -1 && errno() == EINVAL);
        /* The clients still open (0xc1d00001, 0x1234, 0xc1d00003) go with the file. */
        check!(close(fd) == 0);
        fd = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(fd >= 0);
        a = Alloc::default();
        a.root = 0x1234;
        check!(ioctl_value(fd, 0x2b, &mut a) == 0 && a.status == 0 && a.object == 0x1234);
        check!(close(fd) == 0);
        /* A control file closed with a live memory object and a live mapping of it: the client
         * and the object go with the file, the mapping keeps its pages until the process ends. */
        fd = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        gfd = open(GPU_NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        mfd = open(NODE.as_ptr(), O_RDWR | O_CLOEXEC);
        check!(fd >= 0 && gfd >= 0 && mfd >= 0);
        check!(root(fd, &mut client, &mut status) == 0 && status == 0);
        dev = Device::default();
        dev.share = client;
        dev.mode = 2;
        check!(make(fd, client, client, hdev, 0x80, payload(&mut dev)) == 0);
        check!(
            sysmem(fd, client, hdev, hbig, client, 0, 0x2000, &mut mem) == 0 && mem.limit == 0x1fff
        );
        check!(sysmem(fd, client, hdev, hnote, hdev, 13, 0x1000, &mut mem) == 0);
        check!(map(fd, client, hdev, hbig, 0x1000, 0x1000, mfd, &mut m) == 0);
        big = mmap(
            null_mut(),
            0x1000,
            PROT_READ | PROT_WRITE,
            MAP_SHARED,
            mfd,
            0,
        );
        check!(big != MAP_FAILED && big.add(0).read_volatile() == 0);
        big.add(0).write_volatile(0x33);
        check!(close(mfd) == 0 && close(fd) == 0 && close(gfd) == 0);
        check!(
            big.add(0).read_volatile() == 0x33
                && part.add(4096 + 4).read_volatile() == pattern(4)
                && note.add(5).read_volatile() == 0x5a
        );
    }
    println!(r#"NV_RS_VM_RMAPI_PASS {{"checks":{checks},"gpus":1,"gpu_id":{gpu}}}"#);
    0
}
