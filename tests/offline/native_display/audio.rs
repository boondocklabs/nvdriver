// SPDX-License-Identifier: MIT
#![allow(non_camel_case_types, non_upper_case_globals)]
extern crate self as kernel;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
const DP: u32 = 1;
const HDMI: u32 = 2;
const MUTE: u32 = 0x00730275;
const DP_MUTE: u32 = 0x00731359;
const ENABLE: u32 = 0x00731150;
const CAPS: u32 = 0x00731144;
#[path = "../../../kernel-open/nvidia-modeset/modeset_audio.rs"]
mod audio;
#[path = "../../../kernel-open/nvidia-modeset/modeset_hda.rs"]
mod hda;
static FAIL: AtomicU32 = AtomicU32::new(0);
static RESUME: AtomicI32 = AtomicI32::new(0);
static PUTS: AtomicU32 = AtomicU32::new(0);
static CALLS: Mutex<Vec<(u32, Vec<u8>)>> = Mutex::new(Vec::new());
struct Display {
    caps: Caps,
    h_client: u32,
}
struct Caps {
    os_device_ptr: *mut std::ffi::c_void,
}
#[macro_export]
macro_rules! container_of {
    ($os:expr,$ty:ty,$field:ident) => {
        $os.cast::<$ty>()
    };
}
mod bindings {
    use super::*;
    pub struct Bus {
        pub name: *const std::ffi::c_char,
    }
    unsafe impl Sync for Bus {}
    pub static pci_bus_type: Bus = Bus {
        name: c"pci".as_ptr(),
    };
    pub unsafe fn mutex_lock(_: *mut ()) {}
    pub unsafe fn mutex_unlock(_: *mut ()) {}
    pub unsafe fn device_for_each_child(
        _: *mut device,
        _: *mut std::ffi::c_void,
        _: Option<unsafe extern "C" fn(*mut device, *mut std::ffi::c_void) -> i32>,
    ) -> i32 {
        unreachable!()
    }
    pub unsafe fn get_device(_: *mut device) {
        unreachable!()
    }
    pub unsafe fn put_device(_: *mut device) {
        unreachable!()
    }
    pub const RPM_GET_PUT: u32 = 4;
    pub const RPM_ASYNC: u32 = 1;
    pub const RPM_AUTO: u32 = 8;
    #[repr(C)]
    pub struct pci_dev {
        pub dev: device,
        pub bus: *mut pci_dev,
        pub devfn: u8,
        pub class: u32,
    }
    #[repr(C)]
    pub struct device {
        pub bus: *const Bus,
        pub driver: *mut Bus,
        pub mutex: (),
        pub power: Power,
    }
    pub struct Power {
        pub usage_count: Count,
    }
    pub struct Count {
        pub counter: i32,
    }
    pub fn pci_get_slot(bus: *mut pci_dev, slot: u32) -> *mut pci_dev {
        assert_eq!(slot, 17);
        bus
    }
    pub unsafe fn pci_dev_put(_: *mut pci_dev) {
        PUTS.fetch_add(1, Relaxed);
    }
    pub unsafe fn __pm_runtime_resume(dev: *mut device, flags: i32) -> i32 {
        assert_eq!(flags, 4);
        unsafe { (*dev).power.usage_count.counter += 1 };
        RESUME.load(Relaxed)
    }
    pub unsafe fn __pm_runtime_suspend(dev: *mut device, flags: i32) {
        assert_eq!(flags, 13);
        unsafe { (*dev).power.usage_count.counter -= 1 };
    }
}
static HDA: std::sync::atomic::AtomicPtr<bindings::pci_dev> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
mod pushbuffer {
    use super::*;
    pub fn control<T>(client: u32, command: u32, params: &mut T) -> u32 {
        assert_eq!(client, 0xc1d00001);
        if command == CAPS {
            assert_eq!(
                unsafe { (*HDA.load(Relaxed)).dev.power.usage_count.counter },
                1
            );
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(std::ptr::from_ref(params).cast::<u8>(), size_of::<T>())
        };
        CALLS.lock().unwrap().push((command, bytes.to_vec()));
        (command == FAIL.load(Relaxed)) as u32
    }
}
fn calls(commands: &[u32]) -> Vec<Vec<u8>> {
    let log = std::mem::take(&mut *CALLS.lock().unwrap());
    assert_eq!(log.iter().map(|c| c.0).collect::<Vec<_>>(), commands);
    for (cmd, bytes) in &log {
        assert_eq!(bytes.len(), if *cmd == CAPS { 120 } else { 12 });
        assert_eq!(&bytes[..4], &[0; 4]);
    }
    log.into_iter().map(|c| c.1).collect()
}
fn main() {
    use bindings::*;
    let mut pci = pci_dev {
        dev: device {
            bus: &pci_bus_type,
            driver: std::ptr::null_mut(),
            mutex: (),
            power: Power {
                usage_count: Count { counter: 0 },
            },
        },
        bus: std::ptr::null_mut(),
        devfn: 16,
        class: 0x040300,
    };
    pci.bus = &raw mut pci;
    HDA.store(pci.bus, Relaxed);
    let rm = Display {
        caps: Caps {
            os_device_ptr: (&raw mut pci.dev).cast(),
        },
        h_client: 0xc1d00001,
    };
    let mut a = audio::Audio::default();
    let mut e = [0u8; 96];
    a.update(&rm, 0, 256, HDMI, &e);
    calls(&[]);
    e[0] = 16;
    e[2] = 7;
    e[4] = 100;
    e[5] = 32;
    e[20..24].copy_from_slice(b"TEST");
    e[24..30].copy_from_slice(&[9, 7, 7, 9, 23, 7]);
    e[32..].fill(255);
    a.update(&rm, 0, 256, HDMI, &e);
    let p = calls(&[MUTE, CAPS]);
    assert_eq!(p[0], [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(p[1][108], 5);
    assert_eq!(pci.dev.power.usage_count.counter, 0);
    assert_eq!(PUTS.load(Relaxed), 1);
    e[28] = 127;
    a.update(&rm, 0, 256, HDMI, &e);
    let p = calls(&[MUTE, CAPS]);
    let mut expected = [0u8; 120];
    expected[5] = 1;
    expected[8] = 96;
    expected[12..44].copy_from_slice(&e[..32]);
    expected[21] = 1;
    expected[108] = 7;
    expected[112] = 3;
    assert_eq!(p[1], expected);
    a.update(&rm, 0, 256, HDMI, &e);
    calls(&[]);
    e[5] = 0;
    a.update(&rm, 0, 256, HDMI, &e);
    assert_eq!(calls(&[MUTE, CAPS])[1][108], 3);
    a.disable(&rm, 0, 0);
    let p = calls(&[CAPS, MUTE]);
    assert_eq!((p[0][8], p[0][112], p[1][8]), (0, 0, 1));
    a.update(&rm, 0, 512, DP, &e);
    let p = calls(&[ENABLE, DP_MUTE, CAPS]);
    assert_eq!(
        (p[0][8], p[1][8], p[2][17], p[2][21], p[2][112]),
        (1, 0, 4, 2, 3)
    );
    a.disable(&rm, 0, 512);
    let p = calls(&[CAPS, DP_MUTE, ENABLE]);
    assert_eq!((p[0][112], p[1][8], p[2][8]), (1, 1, 0));
    a.disable(&rm, 0, 0);
    assert_eq!(calls(&[CAPS])[0][112], 0);
    for kind in [3, 4] {
        a.update(&rm, 0, 256, kind, &e);
    }
    calls(&[]);
    FAIL.store(DP_MUTE, Relaxed);
    a.update(&rm, 1, 512, DP, &e);
    calls(&[ENABLE, DP_MUTE]);
    a.disable(&rm, 1, 0);
    assert_eq!(calls(&[ENABLE])[0][8], 0);
    FAIL.store(0, Relaxed);
    a.update(&rm, 0, 256, HDMI, &e);
    calls(&[MUTE, CAPS]);
    FAIL.store(MUTE, Relaxed);
    a.disable(&rm, 0, 0);
    calls(&[CAPS, MUTE]);
    FAIL.store(0, Relaxed);
    a.disable(&rm, 0, 0);
    calls(&[MUTE]);
    a.update(&rm, 0, 256, HDMI, &e);
    calls(&[MUTE, CAPS]);
    FAIL.store(CAPS, Relaxed);
    e[5] = 32;
    a.update(&rm, 0, 256, HDMI, &e);
    calls(&[MUTE, CAPS]);
    a.update(&rm, 0, 512, DP, &e);
    assert_eq!(calls(&[CAPS, MUTE])[0][5], 1);
    FAIL.store(MUTE, Relaxed);
    a.update(&rm, 1, 256, HDMI, &e);
    calls(&[MUTE]);
    a.disable(&rm, 0, 0);
    calls(&[]);
    FAIL.store(0, Relaxed);
    a.update(&rm, 1, 256, HDMI, &e);
    calls(&[MUTE, CAPS]);
    RESUME.store(-19, Relaxed);
    let before = PUTS.load(Relaxed);
    a.disable(&rm, 1, 0);
    calls(&[MUTE]);
    assert_eq!(PUTS.load(Relaxed), before + 1);
    assert_eq!(pci.dev.power.usage_count.counter, 0);
    a.update(&rm, 0, 256, HDMI, &[0; 96]);
    a.disable(&rm, 1, 0);
    calls(&[]);
    RESUME.store(0, Relaxed);
    a.disable(&rm, 0, 0);
    assert_eq!(calls(&[CAPS])[0][112], 0);
    assert_eq!(pci.dev.power.usage_count.counter, 0);
}
