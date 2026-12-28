// SPDX-License-Identifier: MIT
//! Stock UVM initialize and GPU registration against nvidia_rs and its UVM bridge.
//! Build: rustc --edition=2024 -O tools/stock_uvm_register_probe.rs -o target/hardware-hello/stock-uvm-register-probe
//! Run: target/hardware-hello/stock-uvm-register-probe [/dev/stock-nvidia-uvm]

use std::{
    env,
    ffi::{c_char, c_int, c_ulong, CStr},
    fs::{File, OpenOptions},
    io::{self, Write},
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    path::Path,
};

const UVM_INITIALIZE: c_ulong = 0x30000001;
const UVM_REGISTER_GPU: c_ulong = 37;
const UVM_UNREGISTER_GPU: c_ulong = 38;
const RM_ALLOC: c_ulong = rm_request::<RmAlloc>(0x2b);
const RM_CONTROL: c_ulong = rm_request::<RmControl>(0x2a);
const RM_FREE: c_ulong = rm_request::<RmFree>(0x29);

const fn rm_request<T>(command: u8) -> c_ulong {
    (3 << 30) | ((size_of::<T>() as c_ulong) << 16) | ((b'F' as c_ulong) << 8) | command as c_ulong
}

#[repr(C)]
#[derive(Default)]
struct RmAlloc {
    root: u32,
    parent: u32,
    object: u32,
    class: u32,
    params: u64,
    params_size: u32,
    status: u32,
}

#[repr(C)]
struct RmControl {
    client: u32,
    object: u32,
    command: u32,
    flags: u32,
    params: u64,
    params_size: u32,
    status: u32,
}

#[repr(C)]
struct RmFree {
    root: u32,
    parent: u32,
    object: u32,
    status: u32,
}

#[repr(C)]
#[derive(Default)]
struct DeviceAlloc {
    device_id: u32,
    client_share: u32,
    target_client: u32,
    target_device: u32,
    flags: u32,
    pad: u32,
    va_space_size: u64,
    va_start_internal: u64,
    va_limit_internal: u64,
    va_mode: u32,
    pad2: u32,
}

#[repr(C)]
struct SubdeviceAlloc {
    subdevice_id: u32,
}

#[repr(C)]
struct Gid {
    index: u32,
    flags: u32,
    length: u32,
    data: [u8; 256],
}

#[repr(C)]
#[derive(Default)]
struct UvmInit {
    flags: u64,
    status: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Default)]
struct UvmRegister {
    uuid: [u8; 16],
    numa_enabled: u8,
    pad: [u8; 3],
    numa_node_id: i32,
    rm_control_fd: i32,
    client: u32,
    smc_part_ref: u32,
    status: u32,
}

#[repr(C)]
struct UvmUnregister {
    uuid: [u8; 16],
    status: u32,
}

const _: () = {
    assert!(size_of::<RmAlloc>() == 32 && size_of::<RmControl>() == 32);
    assert!(size_of::<RmFree>() == 16 && size_of::<DeviceAlloc>() == 56);
    assert!(size_of::<SubdeviceAlloc>() == 4 && size_of::<Gid>() == 268);
    assert!(size_of::<UvmInit>() == 16 && size_of::<UvmRegister>() == 40);
    assert!(size_of::<UvmUnregister>() == 20);
};

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn strerror(errno: c_int) -> *const c_char;
}

fn error_message(errno: i32) -> String {
    unsafe { CStr::from_ptr(strerror(errno)) }
        .to_string_lossy()
        .into_owned()
}

/// The caller pairs the request with the corresponding C-layout parameter.
unsafe fn request<T>(file: &File, command: c_ulong, value: &mut T) -> (i32, i32) {
    let result = unsafe { ioctl(file.as_raw_fd(), command, std::ptr::from_mut(value)) };
    let errno = if result < 0 {
        io::Error::last_os_error().raw_os_error().unwrap_or(0)
    } else {
        0
    };
    (result, errno)
}

fn rm_alloc<T>(
    control: &File,
    root: u32,
    parent: u32,
    object: u32,
    class: u32,
    params: Option<&mut T>,
) -> Result<u32, ()> {
    let (params, params_size) = params.map_or((0, 0), |params| {
        (
            std::ptr::from_mut(params).expose_provenance() as u64,
            size_of::<T>() as u32,
        )
    });
    let mut alloc = RmAlloc {
        root,
        parent,
        object,
        class,
        params,
        params_size,
        status: 0,
    };
    let (result, errno) = unsafe { request(control, RM_ALLOC, &mut alloc) };
    if result < 0 {
        eprintln!(
            "RM_ALLOC(0x{class:x}) ioctl failed: {}",
            error_message(errno)
        );
        return Err(());
    }
    if alloc.status != 0 {
        eprintln!("RM_ALLOC(0x{class:x}) status=0x{:x}", alloc.status);
        return Err(());
    }
    Ok(alloc.object)
}

fn parse_uuid(data: &[u8]) -> Option<[u8; 16]> {
    let Some(ascii) = data.strip_prefix(b"GPU-") else {
        return data.get(..16)?.try_into().ok();
    };
    let mut bytes = ascii.iter().copied().peekable();
    let mut uuid = [0; 16];
    for output in &mut uuid {
        while bytes.peek() == Some(&b'-') {
            bytes.next();
        }
        let high = char::from(bytes.next()?).to_digit(16)?;
        let low = char::from(bytes.next()?).to_digit(16)?;
        *output = ((high << 4) | low) as u8;
    }
    matches!(bytes.next(), None | Some(0)).then_some(uuid)
}

fn gpu_uuid(control: &File, client: u32, subdevice: u32) -> Result<[u8; 16], u8> {
    let mut gid = Gid {
        index: 0,
        flags: 0,
        length: 256,
        data: [0; 256],
    };
    let mut rm = RmControl {
        client,
        object: subdevice,
        command: 0x2080014a,
        flags: 0,
        params: (&raw mut gid).expose_provenance() as u64,
        params_size: size_of::<Gid>() as u32,
        status: 0,
    };
    let (result, errno) = unsafe { request(control, RM_CONTROL, &mut rm) };
    if result < 0 || rm.status != 0 {
        eprintln!(
            "GET_GID_INFO failed: errno={errno} status=0x{:x}",
            rm.status
        );
        return Err(5);
    }
    parse_uuid(&gid.data[..(gid.length as usize).min(gid.data.len())]).ok_or_else(|| {
        eprintln!(
            "GET_GID_INFO returned malformed/truncated UUID (length={})",
            gid.length
        );
        5
    })
}

fn open(path: &Path, exit: u8) -> Result<File, u8> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            let error = error_message(error.raw_os_error().unwrap_or(0));
            if exit == 6 {
                eprintln!("open {} failed: {error}", path.display());
            } else {
                eprintln!("open {}: {error}", path.display());
            }
            exit
        })
}

fn run(path: &Path) -> Result<u8, u8> {
    let control = open(Path::new("/dev/nvidiactl"), 1)?;
    // Opening the GPU registers its fuse-derived UUID.
    let _gpu = open(Path::new("/dev/nvidia0"), 1)?;

    let client = rm_alloc::<()>(&control, 0, 0, 0, 0x0041, None).map_err(|()| 2u8)?;
    // The client owns all subordinate allocations. Finish every UVM
    // operation (and close its fd) before freeing that client, even on errors.
    let outcome = register_gpu(path, &control, client);
    if client != 0 {
        let mut free = RmFree {
            root: client,
            parent: client,
            object: client,
            status: 0,
        };
        let (rc, errno) = unsafe { request(&control, RM_FREE, &mut free) };
        if rc < 0 || free.status != 0 {
            eprintln!(
                "RM_FREE(0x{client:x}) failed: errno={errno} status=0x{:x}",
                free.status
            );
            if matches!(outcome, Ok(0)) {
                return Err(10);
            }
        }
    }
    outcome
}

fn register_gpu(path: &Path, control: &File, client: u32) -> Result<u8, u8> {
    let device = 0x80000001;
    let mut device_params = DeviceAlloc::default();
    rm_alloc(
        control,
        client,
        client,
        device,
        0x0080,
        Some(&mut device_params),
    )
    .map_err(|()| 3u8)?;
    let subdevice = 0x20800001;
    let mut subdevice_params = SubdeviceAlloc { subdevice_id: 0 };
    rm_alloc(
        control,
        client,
        device,
        subdevice,
        0x2080,
        Some(&mut subdevice_params),
    )
    .map_err(|()| 4u8)?;
    let uuid = gpu_uuid(control, client, subdevice)?;
    print!("GPU0 UUID (bin): ");
    for value in uuid {
        print!("{value:02x}");
    }
    println!();
    let _ = io::stdout().flush();

    let uvm = open(path, 6)?;
    let mut init = UvmInit::default();
    let (result, errno) = unsafe { request(&uvm, UVM_INITIALIZE, &mut init) };
    println!(
        "UVM_INITIALIZE: rc={result} errno={errno} rmStatus=0x{:x}",
        init.status
    );
    let _ = io::stdout().flush();
    if result < 0 || init.status != 0 {
        return Err(7);
    }

    let mut registration = UvmRegister {
        uuid,
        rm_control_fd: -1,
        ..Default::default()
    };
    let (result, errno) = unsafe { request(&uvm, UVM_REGISTER_GPU, &mut registration) };
    println!(
        "UVM_REGISTER_GPU: rc={result} errno={errno} rmStatus=0x{:x} numaEnabled={} numaNodeId={}",
        registration.status, registration.numa_enabled, registration.numa_node_id
    );
    let _ = io::stdout().flush();
    let mut exit = 8;
    if result == 0 && registration.status == 0 {
        let mut unregister = UvmUnregister { uuid, status: 0 };
        let (result, errno) = unsafe { request(&uvm, UVM_UNREGISTER_GPU, &mut unregister) };
        println!(
            "UVM_UNREGISTER_GPU: rc={result} errno={errno} rmStatus=0x{:x}",
            unregister.status
        );
        let _ = io::stdout().flush();
        exit = if result == 0 && unregister.status == 0 {
            0
        } else {
            9
        };
    }
    Ok(exit)
}

fn main() -> std::process::ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let path = args
        .next()
        .unwrap_or_else(|| "/dev/stock-nvidia-uvm".into());
    if args.next().is_some() || path.is_empty() || path.as_bytes().starts_with(b"-") {
        eprintln!(
            "usage: {} [/dev/stock-nvidia-uvm]",
            program.to_string_lossy()
        );
        return std::process::ExitCode::from(2);
    }
    std::process::ExitCode::from(run(Path::new(&path)).unwrap_or_else(|exit| exit))
}
