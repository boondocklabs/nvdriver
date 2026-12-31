"""Drive NVKMS IDLE_BASE_CHANNEL with simulated MMIO, time and file ownership."""
import sys
from pathlib import Path
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402


class IdleBaseChannelTests(unittest.TestCase):
    def test_idle_base_channel(self):
        driver = KERNEL / "nvidia-modeset"
        core = KERNEL.parent / "src/nvidia"
        validation = (core / "src/nvkms/mod.rs").read_text()
        protocol = (core / "src/nvkms/protocol.rs").read_text()
        sender = (core / "kernel/modeset_ffi.rs").read_text()
        controls = (driver / "nvkms_display_controls_native.rs").read_text()
        permissions = (driver / "nvkms_permissions_native.rs").read_text()
        device = (driver / "nvkms_device_native.rs").read_text()
        queries = (driver / "nvkms_queries_native.rs").read_text()
        backend = (driver / "modeset_backend_native.rs").read_text()
        session = (driver / "modeset_display_session_native.rs").read_text()
        push = (driver / "modeset_pushbuffer_native.rs").read_text()
        run_rust_case(r"""
#![allow(dead_code)]
use std::{cell::{Cell, UnsafeCell}, ffi::c_void, ptr};
const EPERM: i32 = -1;
const EINVAL: i32 = -22;
type Status<T = ()> = Result<T, i32>;
static OPEN_LOCK: u8 = 4;
static KMS_LOCK: u8 = 8;
thread_local! {
    static LOCKS: Cell<u8> = const { Cell::new(0) };
    static PINS: Cell<u32> = const { Cell::new(0) };
    static TIME: Cell<i64> = const { Cell::new(0) };
    static STEP: Cell<i64> = const { Cell::new(700_000_000) };
    static DRAIN: Cell<*mut u32> = const { Cell::new(ptr::null_mut()) };
    static GONE: Cell<bool> = const { Cell::new(false) };
}
struct Opaque;
impl Opaque {
    fn cast_into(lock: *const u8) -> u8 { unsafe { *lock } }
}
struct Guard(u8);
impl Guard {
    fn lock(bit: u8) -> Self {
        assert_eq!(LOCKS.get(), match bit { 2 => 1, 8 => 4, _ => 0 });
        LOCKS.set(LOCKS.get() | bit);
        Self(bit)
    }
}
impl Drop for Guard {
    fn drop(&mut self) { LOCKS.set(LOCKS.get() & !self.0) }
}
fn owner_lock() -> Guard { Guard::lock(1) }
mod kernel {
    pub mod bindings {
        use super::super::*;
        pub const TASK_UNINTERRUPTIBLE: u32 = 2;
        pub unsafe fn readl(addr: *mut c_void) -> u32 {
            assert_eq!((LOCKS.get(), PINS.get()), (12, 1));
            unsafe { addr.cast::<u32>().read_volatile() }
        }
        pub unsafe fn ktime_get() -> i64 {
            assert_eq!(LOCKS.get(), 0);
            TIME.set(TIME.get() + STEP.get());
            TIME.get()
        }
        pub unsafe fn usleep_range_state(low: u32, high: u32, state: u32) {
            assert_eq!((low, high, state), (100, 200, TASK_UNINTERRUPTIBLE));
            assert_eq!((LOCKS.get(), PINS.get()), (0, 1));
            let drain = DRAIN.replace(ptr::null_mut());
            if !drain.is_null() { unsafe { drain.write(*drain.add(1)); } }
        }
    }
}
mod nv_rs_core {
    pub mod nvkms {
        use super::super::EINVAL;
""" + function(protocol, "check_addr_and_size")
            + "pub " + function(validation, "validate_idle_base_channel") + """
    }
}
unsafe """ + function(sender, "nv_rs_nvkms_validate_idle_base_channel") + """
struct Request { address: u64, size: u32, args: [u32; 5], reply: Cell<[u32; 4]> }
impl Request {
""" + function(device, "exact", "    ") + """
    fn read<T>(&self) -> Status<[u32; 5]> {
        assert_eq!(size_of::<T>(), 20);
        assert_eq!((LOCKS.get(), PINS.get()), (0, 0));
        Ok(self.args)
    }
    fn write(&self, offset: usize, value: &[u32; 4]) -> Status {
        assert_eq!((LOCKS.get(), PINS.get()), (0, 0));
        assert_eq!(offset, 20);
        self.reply.set(*value);
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Device { handle: u32, gpu: u32, display: *mut backend::KmsDevice }
struct State { devices: [Device; 1] }
impl State {
""" + function(device, "device", "    ") + """
}
struct File { id: u64, state: State }
impl File {
    fn id(&self) -> u64 { self.id }
    fn with_state<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        let _guard = Guard::lock(2);
        f(&self.state)
    }
}
mod permissions {
    use super::*;
    const SUB_OWNER: u32 = 3;
    const MODESET: u32 = 2;
    unsafe fn nv_rs_nvkms_ownership_is_owner(gpu: u32, id: u64, h: u32) -> bool {
        assert_eq!((LOCKS.get(), gpu, h), (3, 7, 1));
        id == 1
    }
    unsafe fn nv_rs_nvkms_perm_has(id: u64, gpu: u32, kind: u32) -> bool {
        assert_eq!((LOCKS.get(), gpu, kind), (3, 7, SUB_OWNER));
        id == 2
    }
""" + function(permissions, "granting_device") + "pub(super) " + function(permissions, "require_sub_owner") + """
}
mod pushbuffer {
    use super::{kernel::bindings, c_void};
    const GET_OFFSET: usize = 4;
    pub(super) """ + function(push, "read_get") + """
}
mod backend {
    use super::{*, kernel::bindings};
    pub const CHANNEL_STRIDE: usize = 4096;
    pub struct Display {
        pub bar: *mut c_void, pub num_heads: u32,
        pub hw_channels_ready: bool, pub win_ready: [bool; 4],
    }
    impl Display {
""" + function(session, "window_control", "    ") + """
    }
    #[derive(Clone,Copy,Default)]
    pub struct Head { pub active: bool, pub hw_active: bool }
    pub struct KmsDevice {
        pub heads: UnsafeCell<[Head; 4]>, pub display: Display, pub removing: UnsafeCell<bool>,
    }
    impl KmsDevice {
        fn paused(&self) -> bool { false }
        pub(super) """ + function(backend, "busy_base_channels", "    ") + """
    }
}
mod queries {
    use super::*;
    type Display = backend::KmsDevice;
    pub(super) struct RetainedDevice(*mut Display);
    unsafe fn kms_standalone_retain_device(raw: *const Display) -> *mut Display {
        assert_eq!((LOCKS.get(), PINS.get()), (3, 0));
        if GONE.get() { return ptr::null_mut(); }
        PINS.set(1);
        raw.cast_mut()
    }
    unsafe fn kms_standalone_put_device(_: *mut Display) {
        assert_eq!((LOCKS.get(), PINS.replace(0)), (0, 1));
    }
    impl RetainedDevice {
        pub(super) unsafe """ + function(queries, "retain", "    ")
            + "pub(super) " + function(queries, "busy_base_channels", "    ") + """
    }
    impl Drop for RetainedDevice {
""" + function(queries, "drop", "    ") + """
    }
}
mod controls {
    use super::*;
    pub(super) """ + function(controls, "idle_base_channel") + function(controls, "wait_base_channels") + """
}
fn main() {
    let mut bar = vec![0u32; 0x14000 / 4];
    let ctrl = |head: usize| (0x10000 + head * 4096) / 4;
    let mut device = backend::KmsDevice {
        heads: UnsafeCell::new([backend::Head::default(); 4]),
        display: backend::Display {
            bar: bar.as_mut_ptr().cast(), num_heads: 4, hw_channels_ready: true, win_ready: [true; 4],
        },
        removing: UnsafeCell::new(false),
    };
    let mut file = File { id: 1, state: State { devices: [
        Device { handle: 1, gpu: 7, display: &raw mut device }
    ] } };
    let mut req = Request { size: 36, address: 4096, args: [1, 1, 0, 0, 0], reply: Cell::new([0; 4]) };
    let run = |file: &File, req: &Request, expected: Status, reply: [u32; 4]| {
        TIME.set(0);
        req.reply.set([0xaa; 4]);
        assert_eq!(controls::idle_base_channel(file, req), expected);
        assert_eq!(req.reply.get(), if expected.is_ok() { reply } else { [0xaa; 4] });
        assert_eq!((LOCKS.get(), PINS.get()), (0, 0));
    };
    let idle = [0; 4];
    let busy = [1, 0, 0, 0];
    bar[ctrl(0) + 1] = 5;
    run(&file, &req, Ok(()), idle);
    device.heads.get_mut()[0].active = true;
    run(&file, &req, Ok(()), busy);
    assert_eq!(TIME.get(), 2_800_000_000);
    STEP.set(10_000_000);
    run(&file, &req, Ok(()), busy);
    assert_eq!(TIME.get(), 2_020_000_000);
    STEP.set(700_000_000);
    DRAIN.set(&raw mut bar[ctrl(0)]);
    run(&file, &req, Ok(()), idle);
    assert!(TIME.get() < 2_000_000_000);
    bar[ctrl(0)] = 0;
    req.args[1] = 2;
    run(&file, &req, Ok(()), idle);
    req.args[1] = 1;
    device.display.num_heads = 0;
    run(&file, &req, Ok(()), idle);
    device.display.num_heads = 4;
    bar[ctrl(0) + 1] = 0;
    run(&file, &req, Ok(()), idle);
    bar[ctrl(0)] = u32::MAX;
    bar[ctrl(0) + 1] = u32::MAX;
    run(&file, &req, Ok(()), busy);
    req.args[1] = 0;
    for head in 1..4 {
        bar[ctrl(head) + 1] = 9;
        req.args[head + 1] = 1;
        device.heads.get_mut()[head].hw_active = true;
        run(&file, &req, Ok(()), idle);
        device.heads.get_mut()[head].active = true;
        let mut selected = idle;
        selected[head] = 1;
        run(&file, &req, Ok(()), selected);
        device.display.win_ready[head] = false;
        run(&file, &req, Ok(()), idle);
        device.display.win_ready[head] = true;
        req.args[head + 1] = 0;
        run(&file, &req, Ok(()), idle);
    }
    req.args = [1; 5];
    run(&file, &req, Ok(()), [1; 4]);
    req.size = 32;
    run(&file, &req, Err(EINVAL), idle);
    req.size = 36;
    for address in [0, u64::MAX] {
        req.address = address;
        run(&file, &req, Err(EINVAL), idle);
    }
    req.address = 4096;
    for handle in [0, 2] {
        req.args[0] = handle;
        run(&file, &req, Err(EPERM), idle);
    }
    req.args[0] = 1;
    GONE.set(true);
    run(&file, &req, Err(EPERM), idle);
    GONE.set(false);
    file.id = 3;
    run(&file, &req, Err(EPERM), idle);
    file.id = 2;
    run(&file, &req, Ok(()), [1; 4]);
    device.display.hw_channels_ready = false;
    run(&file, &req, Ok(()), idle);
    device.display.hw_channels_ready = true;
    *device.removing.get_mut() = true;
    run(&file, &req, Ok(()), idle);
    *device.removing.get_mut() = false;
    device.display.bar = ptr::null_mut();
    assert!(device.display.bar.is_null());
    run(&file, &req, Ok(()), idle);
    file.state.devices[0].display = ptr::null_mut();
    run(&file, &req, Ok(()), idle);
    assert_eq!(TIME.get(), 0);
}
""", "idle_base_channel", cfg=("nv_rs_modeset_unified",))


if __name__ == "__main__":
    unittest.main()
