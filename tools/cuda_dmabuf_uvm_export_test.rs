// SPDX-License-Identifier: MIT
//! Live CUDA VA dma-buf export and retained-mapping test for nvidia_rs.
//! Build: rustc --edition=2024 -O tools/cuda_dmabuf_uvm_export_test.rs -o target/cuda_dmabuf_uvm_export_test
//! Run: target/cuda_dmabuf_uvm_export_test [/path/to/libcuda.so.1]

mod cuda_uvm_probe;
mod nv_rs_dmabuf;

use cuda_uvm_probe::{Context, Device, DevicePtr, Library, Status};
use nv_rs_dmabuf::{ALLOW_MMAP, EFAULT, EINVAL};
use std::{
    env,
    ffi::{c_char, c_int, c_long, c_uint, c_void, CStr, CString},
    io,
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::ffi::OsStrExt,
    },
    process::ExitCode,
    ptr,
    sync::atomic::{fence, Ordering},
};

const SIZE: usize = 4 << 20;
const SUB: usize = 1 << 20;
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;
const MAP_PRIVATE: i32 = 2;
const MAP_ANONYMOUS: i32 = 0x20;
const SIGBUS: i32 = 7;
const SIGSEGV: i32 = 11;
const SIGCHLD: i32 = 17;
const SIGALRM: i32 = 14;
const CLONE_VM: i32 = 0x100;
type Handler = extern "C" fn(c_int);

unsafe extern "C" {
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
    fn mprotect(address: *mut c_void, length: usize, protection: c_int) -> c_int;
    fn lseek(fd: c_int, offset: i64, whence: c_int) -> i64;
    fn sysconf(name: c_int) -> c_long;
    fn signal(signal: c_int, handler: Handler) -> usize;
    fn alarm(seconds: c_uint) -> c_uint;
    fn write(fd: c_int, data: *const c_void, length: usize) -> isize;
    fn _exit(status: c_int) -> !;
    fn clone(
        start: extern "C" fn(*mut c_void) -> c_int,
        stack: *mut c_void,
        flags: c_int,
        arg: *mut c_void,
        ...
    ) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, flags: c_int) -> c_int;
    fn strerror(errno: c_int) -> *const c_char;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Location {
    kind: i32,
    id: Device,
}

#[repr(C)]
struct Allocation {
    kind: i32,
    handle_types: i32,
    location: Location,
    windows_metadata: *mut c_void,
    flags: [u8; 8],
}

#[repr(C)]
struct Access {
    location: Location,
    flags: i32,
}

const _: () = {
    assert!(size_of::<Allocation>() == 32 && size_of::<Access>() == 12);
};

macro_rules! cuda_api {
    ($($field:ident: ($($input:ty),*) => $name:literal;)*) => {
        struct Cuda {
            $($field: unsafe extern "C" fn($($input),*) -> Status,)*
        }

        impl Cuda {
            fn load(library: &Library) -> Result<Self, String> {
                Ok(Self {
                    $($field: {
                        let name = concat!($name, "\0");
                        let name = CStr::from_bytes_with_nul(name.as_bytes()).expect("literal symbol");
                        let address = library.symbol(name).map_err(|_| format!("dlsym {}", $name))?;
                        // The CUDA driver declares the signature associated with this API name.
                        unsafe { std::mem::transmute(address.as_ptr()) }
                    },)*
                })
            }
        }
    };
}

cuda_api! {
    init: (u32) => "cuInit";
    device: (*mut Device, i32) => "cuDeviceGet";
    context: (*mut Context, u32, Device) => "cuCtxCreate_v2";
    sync: () => "cuCtxSynchronize";
    alloc: (*mut DevicePtr, usize) => "cuMemAlloc_v2";
    free: (DevicePtr) => "cuMemFree_v2";
    write_device: (DevicePtr, *const c_void, usize) => "cuMemcpyHtoD_v2";
    read_device: (*mut c_void, DevicePtr, usize) => "cuMemcpyDtoH_v2";
    destroy: (Context) => "cuCtxDestroy_v2";
    granularity: (*mut usize, *const Allocation, i32) => "cuMemGetAllocationGranularity";
    create: (*mut u64, usize, *const Allocation, u64) => "cuMemCreate";
    reserve: (*mut DevicePtr, usize, usize, DevicePtr, u64) => "cuMemAddressReserve";
    map: (DevicePtr, usize, usize, u64, u64) => "cuMemMap";
    access: (DevicePtr, usize, *const Access, usize) => "cuMemSetAccess";
    unmap: (DevicePtr, usize) => "cuMemUnmap";
    release: (u64) => "cuMemRelease";
    free_address: (DevicePtr, usize) => "cuMemAddressFree";
}

fn check(status: Status, call: &str) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("FAIL: {call} -> CUresult={status}"))
    }
}

fn errno() -> i32 {
    io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn error_message(error: i32) -> String {
    unsafe { CStr::from_ptr(strerror(error)) }
        .to_string_lossy()
        .into_owned()
}

struct Mapping {
    address: *mut u8,
    bytes: usize,
}

impl Mapping {
    fn new(bytes: usize, protection: i32, flags: i32, fd: RawFd) -> Result<Self, i32> {
        let address = unsafe { mmap(ptr::null_mut(), bytes, protection, flags, fd, 0) };
        if address.addr() == usize::MAX {
            Err(errno())
        } else {
            Ok(Self {
                address: address.cast(),
                bytes,
            })
        }
    }

    fn copy_to(&self, output: &mut [u8]) {
        assert!(output.len() <= self.bytes);
        unsafe { ptr::copy_nonoverlapping(self.address, output.as_mut_ptr(), output.len()) };
    }

    fn copy_from(&mut self, input: &[u8]) {
        assert!(input.len() <= self.bytes);
        unsafe { ptr::copy_nonoverlapping(input.as_ptr(), self.address, input.len()) };
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { munmap(self.address.cast(), self.bytes) };
    }
}

extern "C" fn on_alarm(_: c_int) {
    const MESSAGE: &[u8] = b"RESULT: FAIL (watchdog timeout)\n";
    unsafe {
        write(1, MESSAGE.as_ptr().cast(), MESSAGE.len());
        _exit(124);
    }
}

extern "C" fn on_read_fault(_: c_int) {
    unsafe { _exit(2) };
}

extern "C" fn read_byte(address: *mut c_void) -> c_int {
    // No allocator or std code runs in the child sharing the parent's VM.
    unsafe {
        signal(SIGBUS, on_read_fault);
        signal(SIGSEGV, on_read_fault);
        c_int::from(address.cast::<u8>().read_volatile() != 0x3c)
    }
}

fn retained_byte_is_readable(address: *mut u8) -> bool {
    // CLONE_VM shares this very mapping. The child has its own signal handlers
    // and stack so a failed volatile load cannot unwind the Rust test process.
    let mut stack = vec![0u128; (64 << 10) / size_of::<u128>()];
    let top = unsafe { stack.as_mut_ptr().add(stack.len()) }.cast();
    let pid = unsafe { clone(read_byte, top, CLONE_VM | SIGCHLD, address.cast()) };
    if pid < 0 {
        return false;
    }
    let mut status = 0;
    loop {
        if unsafe { waitpid(pid, &mut status, 0) } == pid {
            return status == 0;
        }
        if errno() != 4 {
            return false;
        }
    }
}

#[derive(Default)]
struct Report(u32);

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        let verdict = if ok { "PASS" } else { "FAIL" };
        println!("{verdict}: {name} - {detail}");
        self.0 += u32::from(!ok);
    }
}

fn allocation_note(result: &Result<OwnedFd, (u32, i32)>) -> (i32, u32, i32) {
    match result {
        Ok(fd) => (fd.as_raw_fd(), 0, 0),
        Err((status, error)) => (-1, *status, *error),
    }
}

fn reply_rollback(address: DevicePtr, report: &mut Report) {
    const NAME: &str = "a reply that cannot be copied back leaves no fd";
    let Some((uvm, request)) = nv_rs_dmabuf::reply_probe(address, SIZE) else {
        report.check(NAME, false, "no UVM/RM fd pair exports it");
        return;
    };
    const SC_PAGESIZE: i32 = 30;
    let page_size = unsafe { sysconf(SC_PAGESIZE) };
    if page_size <= 0 {
        report.check(NAME, false, "sysconf(_SC_PAGESIZE) failed");
        return;
    }
    let mapping = match Mapping::new(
        page_size as usize,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        -1,
    ) {
        Ok(mapping) => mapping,
        Err(error) => {
            report.check(NAME, false, format_args!("mmap: {}", error_message(error)));
            return;
        }
    };
    let ioctl_request = mapping.address.cast();
    unsafe { ptr::write(ioctl_request, request) };
    if unsafe { mprotect(mapping.address.cast(), mapping.bytes, PROT_READ) } != 0 {
        report.check(
            NAME,
            false,
            format_args!("mprotect: {}", error_message(errno())),
        );
        return;
    }
    let before = nv_rs_dmabuf::count_fds();
    let (result, error) = unsafe { nv_rs_dmabuf::submit(uvm, ioctl_request) };
    let after = nv_rs_dmabuf::count_fds();
    let description = if result == 0 {
        "ok".into()
    } else {
        error_message(error)
    };
    report.check(
        NAME,
        result == -1 && error == EFAULT && before >= 0 && before == after,
        format_args!("ioctl {result} ({description}), fds {before} -> {after}"),
    );
}

fn compare_full(report: &mut Report, name: &str, actual: &[u8], expected: &[u8]) {
    if let Some(index) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        report.check(
            name,
            false,
            format_args!(
                "first diff at 0x{index:x}: got {:02x} want {:02x}",
                actual[index], expected[index]
            ),
        );
    } else {
        report.check(name, true, "4 MiB match");
    }
}

struct Vmm {
    address: DevicePtr,
    handle: u64,
    bytes: usize,
}

impl Vmm {
    fn new(
        cuda: &Cuda,
        bytes: usize,
        allocation: &Allocation,
        access: &Access,
    ) -> Result<Self, String> {
        let mut handle = 0;
        let mut address = 0;
        check(
            unsafe { (cuda.create)(&mut handle, bytes, allocation, 0) },
            "cuMemCreate",
        )?;
        check(
            unsafe { (cuda.reserve)(&mut address, bytes, 0, 0, 0) },
            "cuMemAddressReserve",
        )?;
        check(
            unsafe { (cuda.map)(address, bytes, 0, handle, 0) },
            "cuMemMap",
        )?;
        check(
            unsafe { (cuda.access)(address, bytes, access, 1) },
            "cuMemSetAccess",
        )?;
        Ok(Self {
            address,
            handle,
            bytes,
        })
    }

    fn release(self, cuda: &Cuda) -> Result<(), String> {
        let unmap = check(
            unsafe { (cuda.unmap)(self.address, self.bytes) },
            "cuMemUnmap",
        );
        let release = check(unsafe { (cuda.release)(self.handle) }, "cuMemRelease");
        let free = check(
            unsafe { (cuda.free_address)(self.address, self.bytes) },
            "cuMemAddressFree",
        );
        unmap.and(release).and(free)
    }
}

fn check_retained(cuda: &Cuda, dev: Device, report: &mut Report) -> Result<(), String> {
    let location = Location { kind: 1, id: dev };
    let allocation = Allocation {
        kind: 1,
        handle_types: 0,
        location,
        windows_metadata: ptr::null_mut(),
        flags: [0; 8],
    };
    let access = Access { location, flags: 3 };
    let mut granularity = 0;
    check(
        unsafe { (cuda.granularity)(&mut granularity, &allocation, 0) },
        "cuMemGetAllocationGranularity",
    )?;
    if granularity == 0 {
        report.check(
            "cuMemGetAllocationGranularity non-zero",
            false,
            "granularity=0",
        );
        return Ok(());
    }
    let bytes = SUB.div_ceil(granularity) * granularity;
    let allocation1 = Vmm::new(cuda, bytes, &allocation, &access)?;
    let exported = nv_rs_dmabuf::export(allocation1.address, bytes, ALLOW_MMAP);
    let (raw_fd, status, error) = allocation_note(&exported);
    let mapping = match exported
        .as_ref()
        .map_err(|_| error)
        .and_then(|fd| Mapping::new(bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd.as_raw_fd()))
    {
        Ok(mapping) => mapping,
        Err(error) => {
            report.check(
                "mmap of a cuMemMap export",
                false,
                format_args!(
                    "export fd={raw_fd} status=0x{status:x}, mmap {}",
                    error_message(error)
                ),
            );
            allocation1.release(cuda)?;
            return Ok(());
        }
    };
    let mut fresh = Vec::<u8>::new();
    if fresh.try_reserve_exact(bytes).is_err() {
        report.check("mmap of a cuMemMap export", false, "host allocation failed");
        drop(mapping);
        allocation1.release(cuda)?;
        return Ok(());
    }
    fresh.resize(bytes, 0x5a);
    unsafe { mapping.address.write_volatile(0x3c) };
    fence(Ordering::SeqCst);
    let before = retained_byte_is_readable(mapping.address);
    allocation1.release(cuda)?;
    let after = retained_byte_is_readable(mapping.address);
    let allocation2 = Vmm::new(cuda, bytes, &allocation, &access)?;
    check(
        unsafe { (cuda.write_device)(allocation2.address, fresh.as_ptr().cast(), bytes) },
        "cuMemcpyHtoD_v2",
    )?;
    if after {
        unsafe { mapping.address.write_bytes(0x77, bytes) };
    }
    fence(Ordering::SeqCst);
    check(
        unsafe { (cuda.read_device)(fresh.as_mut_ptr().cast(), allocation2.address, bytes) },
        "cuMemcpyDtoH_v2",
    )?;
    let untouched = fresh.iter().all(|&value| value == 0x5a);
    report.check(
        "the dma-buf keeps freed memory",
        before && after && untouched,
        format_args!(
            "before the free: {}; after: {}; new allocation {}",
            if before { "readable" } else { "NOT readable" },
            if after {
                "still holds the data"
            } else {
                "lost the data or faults"
            },
            if untouched {
                "untouched"
            } else {
                "CHANGED by writes to the freed export"
            }
        ),
    );
    drop(mapping);
    allocation2.release(cuda)?;
    Ok(())
}

fn run(cuda: &Cuda) -> Result<bool, String> {
    let mut device = 0;
    let mut context = ptr::null_mut();
    let mut address = 0;
    check(unsafe { (cuda.init)(0) }, "p_cuInit(0)")?;
    check(
        unsafe { (cuda.device)(&mut device, 0) },
        "p_cuDeviceGet(&dev, 0)",
    )?;
    check(
        unsafe { (cuda.context)(&mut context, 0, device) },
        "p_cuCtxCreate_v2(&ctx, 0, dev)",
    )?;
    let allocation = check(
        unsafe { (cuda.alloc)(&mut address, SIZE) },
        "p_cuMemAlloc_v2(&d, SZ)",
    );
    let result = allocation.and_then(|()| {
        let outcome = export_and_check(cuda, device, address);
        let free = check(unsafe { (cuda.free)(address) }, "cuMemFree_v2");
        outcome.and_then(|ok| free.map(|()| ok))
    });
    let destroy = check(unsafe { (cuda.destroy)(context) }, "cuCtxDestroy_v2");
    result.and_then(|ok| destroy.map(|()| ok))
}

fn export_and_check(cuda: &Cuda, device: Device, address: DevicePtr) -> Result<bool, String> {
    let mut report = Report::default();
    println!("cuMemAlloc: 0x{address:x} ({SIZE} bytes)");

    let a: Vec<u8> = (0..SIZE).map(|i| (i * 7 + 1 + (i >> 12)) as u8).collect();
    let b: Vec<u8> = (0..SIZE).map(|i| !(i * 13 + 5 + (i >> 9)) as u8).collect();
    let mut back = vec![0; SIZE];
    check(
        unsafe { (cuda.write_device)(address, a.as_ptr().cast(), SIZE) },
        "p_cuMemcpyHtoD_v2(d, a, SZ)",
    )?;
    check(unsafe { (cuda.sync)() }, "p_cuCtxSynchronize()")?;

    let exported = nv_rs_dmabuf::export(address, SIZE, ALLOW_MMAP);
    let (raw_fd, status, error) = allocation_note(&exported);
    report.check(
        "export whole allocation",
        exported.is_ok(),
        format_args!("fd={raw_fd} status=0x{status:x} errno={error}"),
    );
    let Ok(fd) = exported else {
        println!("RESULT: FAIL ({})", report.0);
        return Ok(false);
    };
    let end = unsafe { lseek(fd.as_raw_fd(), 0, 2) };
    report.check(
        "dma-buf size",
        end == SIZE as i64,
        format_args!("lseek(SEEK_END)={end}"),
    );
    unsafe { lseek(fd.as_raw_fd(), 0, 0) };

    match Mapping::new(SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd.as_raw_fd()) {
        Err(error) => report.check(
            "mmap dma-buf",
            false,
            format_args!("mmap errno={error} ({})", error_message(error)),
        ),
        Ok(mut mapping) => {
            mapping.copy_to(&mut back);
            compare_full(&mut report, "dma-buf reads what CUDA wrote", &back, &a);
            mapping.copy_from(&b);
            fence(Ordering::SeqCst);
            check(unsafe { (cuda.sync)() }, "p_cuCtxSynchronize()")?;
            check(
                unsafe { (cuda.read_device)(back.as_mut_ptr().cast(), address, SIZE) },
                "p_cuMemcpyDtoH_v2(back, d, SZ)",
            )?;
            compare_full(&mut report, "CUDA reads what the dma-buf wrote", &back, &b);
        }
    }

    let sub = nv_rs_dmabuf::export(address + SUB as u64, SUB, ALLOW_MMAP);
    let (raw_fd, status, _) = allocation_note(&sub);
    report.check(
        "export 1 MiB sub-range at +1 MiB",
        sub.is_ok(),
        format_args!("fd={raw_fd} status=0x{status:x}"),
    );
    if let Ok(sub) = sub {
        match Mapping::new(SUB, PROT_READ, MAP_SHARED, sub.as_raw_fd()) {
            Err(error) => report.check("mmap sub-range", false, error_message(error)),
            Ok(mapping) => {
                mapping.copy_to(&mut back[..SUB]);
                let diff = back[..SUB]
                    .iter()
                    .zip(&b[SUB..2 * SUB])
                    .position(|(a, b)| a != b);
                match diff {
                    Some(at) => report.check(
                        "sub-range is the right VRAM",
                        false,
                        format_args!("first diff at +0x{at:x}"),
                    ),
                    None => report.check("sub-range is the right VRAM", true, "1 MiB match"),
                }
            }
        }
    }
    for (address, size, name) in [
        (0x10000, 0x1000, "unmapped GPU address refused"),
        (address, 100, "unaligned size refused"),
    ] {
        let exported = nv_rs_dmabuf::export(address, size, 0);
        let (raw_fd, status, _) = allocation_note(&exported);
        report.check(
            name,
            exported.is_err(),
            format_args!("fd={raw_fd} status=0x{status:x}"),
        );
    }
    match Mapping::new(SUB, PROT_READ, MAP_PRIVATE, fd.as_raw_fd()) {
        Ok(_) => report.check("MAP_PRIVATE mmap refused", false, "mapped"),
        Err(error) => report.check(
            "MAP_PRIVATE mmap refused",
            error == EINVAL,
            error_message(error),
        ),
    }
    reply_rollback(address, &mut report);
    check_retained(cuda, device, &mut report)?;

    drop(fd);
    let ok = report.0 == 0;
    println!(
        "RESULT: {} ({} failed)",
        if ok { "PASS" } else { "FAIL" },
        report.0
    );
    Ok(ok)
}

fn main() -> ExitCode {
    let path = env::args_os()
        .nth(1)
        .unwrap_or_else(|| "libcuda.so.1".into());
    let library = CString::new(path.as_bytes()).expect("arguments cannot contain null bytes");
    unsafe {
        signal(SIGALRM, on_alarm);
        alarm(60);
    }
    let outcome = Library::open_path(&library, false)
        .map_err(|error| format!("dlopen {}: {error}", path.to_string_lossy()))
        .and_then(|library| {
            let outcome = Cuda::load(&library).and_then(|cuda| run(&cuda));
            // All CUDA entry points have gone out of scope.
            unsafe { library.close() };
            outcome
        });
    match outcome {
        Ok(ok) => ExitCode::from(u8::from(!ok)),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}
