// SPDX-License-Identifier: MIT
//! Prepare a GP100 CE0 fence page through the RM ABI. The probe never installs GPU PTEs or schedules the packet.
//! Build the shared ABI with cargo build -p nv-rs-abi, then:
//! rustc --edition=2024 -O tools/pascal_rmapi_fence_probe.rs --extern nv_rs_abi=target/debug/libnv_rs_abi.rlib -o target/pascal-rmapi-fence-probe
//! Offline: target/pascal-rmapi-fence-probe --self-test

use nv_rs_abi::{
    CardInfo, RmAlloc, RmApiVersion, RmControl, RmFree, Wire, DRIVER_VERSION, RM_ALLOC_IOCTL,
    RM_CONTROL_IOCTL, RM_FREE_IOCTL,
};
use std::{
    env,
    ffi::{c_char, c_int, c_ulong, c_void, CStr, CString},
    fs::{File, OpenOptions},
    mem::MaybeUninit,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    process::ExitCode,
    ptr,
};

const CONTROL_NODE: &str = "/dev/nvidia-rs-rmapi-ctl";
const DEV: u32 = 0x5c100001;
const SUB: u32 = 0x5c100002;
const VA_SPACE: u32 = 0x5c100003;
const MEMORY: u32 = 0x5c100010;
const GROUP: u32 = 0x5c100020;
const CHANNEL: u32 = 0x5c100021;
const COPY: u32 = 0x5c100022;
const PAGE_BYTES: usize = 4096;
const PREPARE_TIMEOUT_SECONDS: u32 = 30;
const SIGALRM: c_int = 14;
const SIG_UNBLOCK: c_int = 1;

const fn escape(command: u32, bytes: usize) -> u32 {
    (3 << 30) | ((bytes as u32) << 16) | ((b'F' as u32) << 8) | command
}

#[repr(C)]
struct SignalSet {
    words: [c_ulong; 128 / size_of::<c_ulong>()],
}

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
    fn signal(signal: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn sigemptyset(set: *mut SignalSet) -> c_int;
    fn sigaddset(set: *mut SignalSet, signal: c_int) -> c_int;
    fn sigprocmask(how: c_int, set: *const SignalSet, old: *mut SignalSet) -> c_int;
    fn alarm(seconds: u32) -> u32;
    fn _exit(status: c_int) -> !;
    fn sscanf(input: *const c_char, format: *const c_char, ...) -> c_int;
    fn strerror(errno: c_int) -> *const c_char;
}

fn error(prefix: &str) {
    let value = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    let desc = unsafe { CStr::from_ptr(strerror(value)) };
    eprintln!("{prefix}: {}", desc.to_string_lossy());
}

fn fill_fence_page() -> [u8; PAGE_BYTES] {
    let mut page = [0; PAGE_BYTES];
    page[..4].copy_from_slice(&0x200100u32.to_le_bytes());
    // Match the observed CUDA GPFIFO flag pattern, with bit 9 set and bit 8 clear.
    page[4..8].copy_from_slice(&((1u32 << 9) | (8 << 10)).to_le_bytes());
    let packet = [
        0x20018000u32,
        0xc0b5,
        0x20038090,
        0,
        0x200200,
        0x17,
        0x200180c0,
        0x0c,
    ];
    for (slot, word) in page[0x100..].chunks_exact_mut(4).zip(packet) {
        slot.copy_from_slice(&word.to_le_bytes());
    }
    page
}

fn self_test() -> bool {
    let page = fill_fence_page();
    [
        (0, 0x200100),
        (4, 0x2200),
        (0x100, 0x20018000),
        (0x114, 0x17),
        (0x11c, 0x0c),
        (0x200, 0),
    ]
    .into_iter()
    .all(|(offset, expected): (usize, u32)| {
        u32::from_le_bytes(page[offset..offset + 4].try_into().unwrap()) == expected
    })
}

fn open(path: &str, report: bool) -> Result<File, ()> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| {
            if report {
                error(path);
            }
        })
}

fn request(file: &File, command: u32, data: &mut [u8]) -> i32 {
    unsafe { ioctl(file.as_raw_fd(), c_ulong::from(command), data.as_mut_ptr()) }
}

fn exchange<T: Wire, const N: usize>(
    file: &File,
    command: u32,
    value: T,
    phase: &str,
    status: impl FnOnce(&T) -> u32,
) -> Result<T, ()> {
    let mut bytes = [0; N];
    value.encode(&mut bytes).expect("RM wire size");
    if request(file, command, &mut bytes) < 0 {
        error(phase);
        return Err(());
    }
    let reply = T::decode(&bytes).expect("RM wire size");
    let status = status(&reply);
    if status != 0 {
        eprintln!("{phase}: RM status {status:#x}");
        return Err(());
    }
    Ok(reply)
}

struct Rm<'a> {
    file: &'a File,
    client: u32,
}

impl Rm<'_> {
    fn allocate<T>(
        &self,
        parent: u32,
        handle: u32,
        class: u32,
        params: &mut T,
        phase: &str,
    ) -> Result<(), ()> {
        let request = RmAlloc {
            h_root: self.client,
            h_parent: parent,
            h_new: handle,
            class,
            params: ptr::from_mut(params).expose_provenance() as u64,
            rights: 0,
            params_size: size_of::<T>() as u32,
            flags: 0,
            status: 0,
        };
        exchange::<_, 48>(self.file, RM_ALLOC_IOCTL, request, phase, |reply| {
            reply.status
        })?;
        Ok(())
    }

    fn control<T>(&self, object: u32, command: u32, params: &mut T, phase: &str) -> Result<(), ()> {
        let request = RmControl {
            h_client: self.client,
            h_object: object,
            cmd: command,
            flags: 0,
            params: ptr::from_mut(params).expose_provenance() as u64,
            params_size: size_of::<T>() as u32,
            status: 0,
        };
        exchange::<_, 32>(self.file, RM_CONTROL_IOCTL, request, phase, |reply| {
            reply.status
        })?;
        Ok(())
    }

    fn map_memory(&self, object: u32, length: u64, file: &File) -> Result<u64, ()> {
        let mut bytes = [0; 56];
        for (offset, value) in [
            (0, self.client),
            (4, DEV),
            (8, object),
            (48, file.as_raw_fd() as u32),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[24..32].copy_from_slice(&length.to_le_bytes());
        if request(self.file, escape(0x4e, 56), &mut bytes) < 0 {
            error("map");
            return Err(());
        }
        let status = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
        if status != 0 {
            eprintln!("map: RM status {status:#x}");
            return Err(());
        }
        Ok(u64::from_le_bytes(bytes[32..40].try_into().unwrap()))
    }
}

fn select_card(control: &File, bdf: &CStr) -> Result<CardInfo, ()> {
    let mut version = [0; RmApiVersion::SIZE];
    version[8..8 + DRIVER_VERSION.len()].copy_from_slice(DRIVER_VERSION);
    if request(control, escape(0xd2, version.len()), &mut version) != 0
        || RmApiVersion::decode(&version)
            .expect("version wire size")
            .reply
            != 1
    {
        eprintln!("Expected NVIDIA userspace version 580.178.04");
        return Err(());
    }
    let mut cards = [0; CardInfo::SIZE * 32];
    if request(control, escape(0xc8, cards.len()), &mut cards) != 0 {
        error("card info");
        return Err(());
    }

    let (mut domain, mut bus, mut slot, mut function) = (0u32, 0u32, 0u32, 0u32);
    let mut extra: c_char = 0;
    let count = unsafe {
        sscanf(
            bdf.as_ptr(),
            c"%x:%x:%x.%x%c".as_ptr(),
            &raw mut domain,
            &raw mut bus,
            &raw mut slot,
            &raw mut function,
            &raw mut extra,
        )
    };
    if count == 4 {
        let card = cards
            .chunks_exact(CardInfo::SIZE)
            .map(|data| CardInfo::decode(data).expect("card wire size"))
            .find(|card| {
                let pci = card.pci_info;
                card.valid != 0
                    && (
                        pci.domain,
                        u32::from(pci.bus),
                        u32::from(pci.slot),
                        u32::from(pci.function),
                    ) == (domain, bus, slot, function)
            });
        if let Some(card) = card
            && card.pci_info.vendor_id == 0x10de
            && card.pci_info.device_id == 0x15f8
        {
            return Ok(card);
        }
    }
    eprintln!("Expected PCIe Tesla P100 at the requested BDF");
    Err(())
}

struct Mapping(*mut u8);

impl Mapping {
    fn open(file: &File, writable: bool) -> Result<Self, ()> {
        let protection = 1 | if writable { 2 } else { 0 };
        let address = unsafe {
            mmap(
                ptr::null_mut(),
                PAGE_BYTES,
                protection,
                1,
                file.as_raw_fd(),
                0,
            )
        };
        if address.addr() == usize::MAX {
            Err(())
        } else {
            Ok(Self(address.cast()))
        }
    }

    fn read_volatile_word(&self, offset: usize) -> u32 {
        u32::from_le_bytes(std::array::from_fn(|byte| unsafe {
            self.0.add(offset + byte).read_volatile()
        }))
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { munmap(self.0.cast(), PAGE_BYTES) };
    }
}

fn identify_gp100(rm: &Rm<'_>, card: &CardInfo, instance: u32) -> Result<u32, ()> {
    let mut dev = [0u32; 14];
    dev[0] = instance;
    dev[1] = rm.client;
    dev[12] = 2;
    rm.allocate(rm.client, DEV, 0x80, &mut dev, "device")?;
    rm.allocate(DEV, SUB, 0x2080, &mut 0u32, "subdevice")?;

    let mut gpu_id = 0u32;
    let mut arch = [0u32; 4];
    if rm.control(SUB, 0x20800142, &mut gpu_id, "GPU ID").is_err()
        || rm
            .control(SUB, 0x20801701, &mut arch, "GPU architecture")
            .is_err()
        || gpu_id != card.gpu_id
        || arch[0] != 0x130
        || arch[1] != 0
    {
        eprintln!("RM device instance does not identify the selected GP100");
        return Err(());
    }
    Ok(gpu_id)
}

fn create_channel(rm: &Rm<'_>) -> Result<(), ()> {
    let mut channel = [0u8; 0x170];
    channel[8..12].copy_from_slice(&0x200000u32.to_le_bytes());
    channel[16..20].copy_from_slice(&512u32.to_le_bytes());
    let mut class_engine = [COPY, 0, 0, 0];
    if rm
        .allocate(DEV, VA_SPACE, 0x90f1, &mut [0u8; 56], "RM VA space")
        .is_err()
        || rm
            .allocate(
                DEV,
                GROUP,
                0xa06c,
                &mut [0u32, 0, VA_SPACE, 9, 0],
                "CE0 group",
            )
            .is_err()
        || rm
            .allocate(GROUP, CHANNEL, 0xc06f, &mut channel, "GPFIFO channel")
            .is_err()
        || rm
            .allocate(CHANNEL, COPY, 0xc0b5, &mut [0u32; 2], "CE0 object")
            .is_err()
        || rm
            .control(CHANNEL, 0x906f0101, &mut class_engine, "class engine")
            .is_err()
        || class_engine[2] != 0xc0b5
        || class_engine[3] != 9
    {
        eprintln!("Could not verify the CE0 channel route");
        return Err(());
    }
    Ok(())
}

fn prepare_memory(rm: &Rm<'_>, gpu_node: &str, gpu_id: u32) -> Result<(), ()> {
    // NV_MEMORY_ALLOCATION_PARAMS for one uncached system page.
    let mut memory = [0; 128];
    memory[..4].copy_from_slice(&rm.client.to_le_bytes());
    memory[8..12].copy_from_slice(&0xc001u32.to_le_bytes());
    memory[24..28].copy_from_slice(&0x3a000000u32.to_le_bytes());
    memory[64..72].copy_from_slice(&(PAGE_BYTES as u64).to_le_bytes());
    rm.allocate(DEV, MEMORY, 0x3e, &mut memory, "system page")?;

    let map = open(CONTROL_NODE, false);
    let userd_file = open(gpu_node, false);
    let (map, userd_file) = (map?, userd_file?);
    rm.map_memory(MEMORY, PAGE_BYTES as u64, &map)?;
    let userd_address = rm.map_memory(CHANNEL, 0x200, &userd_file)?;
    let cpu = Mapping::open(&map, true);
    let userd = Mapping::open(&userd_file, false);
    let (cpu, userd) = (cpu?, userd?);
    let offset = userd_address as usize & (PAGE_BYTES - 1);
    if offset % 0x200 != 0 {
        return Err(());
    }

    // Only the CPU system page is written. The USERD mapping is read-only.
    let page = fill_fence_page();
    unsafe { ptr::copy_nonoverlapping(page.as_ptr(), cpu.0, PAGE_BYTES) };
    let get = userd.read_volatile_word(offset + 0x88);
    let put = userd.read_volatile_word(offset + 0x8c);
    println!(
        r#"{{"phase":"prepared_no_gpu_mapping_or_schedule","gpu_id":{gpu_id},"rm_engine":9,"gp_get":{get},"gp_put":{put}}}"#
    );
    drop(userd);
    drop(userd_file);
    drop(cpu);
    drop(map);
    Ok(())
}

fn prepare(bdf: &CStr, instance: u32) -> Result<(), ()> {
    let control = open(CONTROL_NODE, true)?;
    let card = select_card(&control, bdf)?;
    let gpu_node = format!("/dev/nvidia-rs-rmapi-gpu{}", card.minor_number);
    let _gpu = open(&gpu_node, true)?;
    let root = RmAlloc {
        h_root: 0,
        h_parent: 0,
        h_new: 0,
        class: 0,
        params: 0,
        rights: 0,
        params_size: 0,
        flags: 0,
        status: 0,
    };
    let root = exchange::<_, 48>(&control, RM_ALLOC_IOCTL, root, "root", |reply| reply.status)?;
    if root.h_new == 0 {
        return Err(());
    }

    let rm = Rm {
        file: &control,
        client: root.h_new,
    };
    let result = if root.class == 0x41 {
        identify_gp100(&rm, &card, instance).and_then(|gpu_id| {
            create_channel(&rm)?;
            prepare_memory(&rm, &gpu_node, gpu_id)
        })
    } else {
        Err(())
    };
    // Release any allocated root, including an unexpected returned class.
    {
        let free = RmFree {
            h_root: rm.client,
            h_parent: 0,
            h_object: rm.client,
            status: 0,
        };
        exchange::<_, 16>(
            &control,
            RM_FREE_IOCTL,
            free,
            "free prepared root",
            |reply| reply.status,
        )?;
    }
    result
}

extern "C" fn on_timeout(_: c_int) {
    unsafe { _exit(124) };
}

fn arm_watchdog() -> bool {
    let mut alarms = MaybeUninit::<SignalSet>::uninit();
    unsafe {
        if signal(SIGALRM, on_timeout) == usize::MAX
            || sigemptyset(alarms.as_mut_ptr()) < 0
            || sigaddset(alarms.as_mut_ptr(), SIGALRM) < 0
            || sigprocmask(SIG_UNBLOCK, alarms.as_ptr(), ptr::null_mut()) < 0
        {
            error("arm preparation watchdog");
            return false;
        }
        alarm(PREPARE_TIMEOUT_SECONDS);
    }
    true
}

fn parse_instance(text: &str) -> Option<u32> {
    if !text.as_bytes().first()?.is_ascii_digit() {
        return None;
    }
    let (digits, radix) =
        if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            (hex, 16)
        } else if text.starts_with('0') {
            (text, 8)
        } else {
            (text, 10)
        };
    if digits.starts_with('+') {
        return None;
    }
    u32::from_str_radix(digits, radix).ok().filter(|&n| n <= 31)
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let remaining: Vec<_> = args.collect();
    match remaining.as_slice() {
        [option] if option == "--self-test" => return u8::from(!self_test()).into(),
        [option, bdf, instance] if option == "--prepare-only" => {
            if let Some(number) = instance.to_str().and_then(parse_instance) {
                if !arm_watchdog() {
                    return 1.into();
                }
                let bdf = CString::new(bdf.as_bytes()).expect("argument without null");
                let result = prepare(&bdf, number);
                unsafe { alarm(0) };
                return u8::from(result.is_err()).into();
            }
        }
        _ => {}
    }
    eprintln!(
        "usage: {} --self-test | --prepare-only BDF RM_DEVICE_INSTANCE",
        program.to_string_lossy()
    );
    2.into()
}
