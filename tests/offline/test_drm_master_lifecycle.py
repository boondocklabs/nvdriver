# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust_case


class TestDrmMasterLifecycle(unittest.TestCase):
    def test_open_and_postclose_own_unique_issuer(self):
        drm = KERNEL / "nvidia-drm"
        driver = (drm / "drm_module_native.rs").read_text()
        src = (drm / "drm_file_native.rs").read_text()
        for hook in ("open", "postclose"):
            self.assertIn(f"{hook}: Some(file::nv_rs_drm_{hook})", driver)
        self.assertIn("KBox::into_raw(owned)", function(src, "nv_rs_drm_open"))
        close = function(src, "nv_rs_drm_postclose")
        clear = close.index(".replace(ptr::null_mut())")
        release = close.index("release_issuer_permissions")
        self.assertLess(clear, release)
        self.assertLess(release, close.index("drop(KBox::from_raw(id))"))

    def test_master_drop_quiesces_outputs_without_console(self):
        drm = KERNEL / "nvidia-drm"
        driver = (drm / "drm_module_native.rs").read_text()
        self.assertIn("master_drop: Some(file::nv_rs_drm_master_drop)", driver)
        source = (drm / "drm_file_native.rs").read_text()
        gem = (drm / "drm_gem_native.rs").read_text()
        gate = gem[gem.index("pub(super) struct DeviceAccess"):gem.index("pub(super) struct GemRef")]
        run_rust_case(r"""
#![allow(non_camel_case_types)]
use core::cell::Cell;
const ENODEV: i32 = -19;
thread_local! {
    static MODESET: Cell<bool> = const { Cell::new(false) };
    static FBDEV: Cell<bool> = const { Cell::new(false) };
    static ENTERED: Cell<bool> = const { Cell::new(false) };
}
fn nv_rs_drm_modeset_enabled() -> bool { MODESET.get() }
fn nv_rs_drm_fbdev_enabled() -> bool { FBDEV.get() }
mod b {
    use super::*;
    pub struct drm_file;
    pub struct drm_device { pub unplugged: bool, pub enters: u32, pub shutdowns: u32, pub master: super::Master }
    pub unsafe fn drm_dev_enter(dev: *mut drm_device, idx: &mut i32) -> bool {
        // SAFETY: The fixture supplies the same device throughout the callback.
        let dev = unsafe { &mut *dev };
        dev.enters += 1;
        if dev.unplugged { return false; }
        assert!(!ENTERED.replace(true));
        *idx = 7;
        true
    }
    pub unsafe fn drm_dev_exit(index: i32) {
        assert_eq!(index, 7);
        assert!(ENTERED.replace(false));
    }
}
struct Master;
impl Master {
    fn release(&self, _: *mut b::drm_file) -> bool { true }
}
mod atomic {
    use super::*;
    pub unsafe fn device(dev: *mut b::drm_device) -> *mut b::drm_device { dev }
}
mod drm_ext {
    use super::*;
    pub unsafe fn drm_atomic_helper_shutdown(dev: *mut b::drm_device) {
        assert!(ENTERED.get());
        // SAFETY: The successful enter keeps the device alive.
        unsafe { (*dev).shutdowns += 1 };
    }
}
""" + gate.replace("pub(super)", "pub(crate)") + 'unsafe extern "C" ' + function(
            source, "nv_rs_drm_master_drop"
        ) + """
fn main() {
    for (modeset, fbdev, unplugged, enters, shutdowns) in [
        (true, false, false, 1, 1), (false, false, false, 0, 0),
        (true, true, false, 0, 0), (true, false, true, 1, 0),
    ] {
        MODESET.set(modeset);
        FBDEV.set(fbdev);
        let mut dev = b::drm_device { unplugged, enters: 0, shutdowns: 0, master: Master };
        // SAFETY: Both fixture objects live through the synchronous callback.
        unsafe { nv_rs_drm_master_drop(&mut dev, &mut b::drm_file) };
        assert_eq!((dev.enters, dev.shutdowns), (enters, shutdowns));
        assert!(!ENTERED.get());
    }
}
""", "drm_master_lifecycle (master drop)")

    def test_root_file_verifies_submitter_and_serializes_rm_updates(self):
        drm = KERNEL / "nvidia-drm"
        driver = (drm / "drm_module_native.rs").read_text()
        self.assertIn("master_set: Some(file::nv_rs_drm_master_set)", driver)
        commit = function((drm / "drm_atomic_native.rs").read_text(), "commit_topology")
        self.assertLess(commit.index("master.record_commit()"), commit.index("drm_atomic_helper_commit("))
        disconnect = function((drm / "drm_registry_native.rs").read_text(), "disconnect_device")
        self.assertLess(disconnect.index("master.retire()"), disconnect.index("drm_dev_unplug("))
        close = function((drm / "drm_file_native.rs").read_text(), "nv_rs_drm_postclose")
        self.assertLess(close.index("master.release(file)"), close.index("release_issuer_permissions"))
        nice = (KERNEL / "nvidia/rmapi_nice.rs").read_text()
        probe = (drm / "drm_master_native.rs").resolve()
        run_rust_case(f'#[path = "{probe}"] mod master;\n' + r"""
extern crate self as kernel;
extern crate self as pin_init;
use std::{ptr, ffi::c_void, sync::atomic::{AtomicBool, Ordering}};
pub unsafe fn raw_init<T>(slot: *mut T, init: T) { unsafe { slot.write(init) } }
#[macro_export] macro_rules! new_mutex { ($value:expr) => { $crate::sync::Mutex(std::sync::Mutex::new($value)) }; }
pub mod sync {
    pub use crate::new_mutex;
    pub struct Mutex<T>(pub std::sync::Mutex<T>);
    impl<T> Mutex<T> {
        pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
    }
}
pub mod task {
    use super::bindings::*;
    pub struct Task;
    impl Task { pub fn current_raw() -> *mut task_struct { &raw mut super::CURRENT } }
}
static RCU: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);
static STOPPING: AtomicBool = AtomicBool::new(false);
static TASK_LOCK: AtomicBool = AtomicBool::new(false);
static LOG: std::sync::Mutex<Vec<(u32,u32,u64)>> = std::sync::Mutex::new(Vec::new());
static QUEUED: AtomicBool = AtomicBool::new(false);
static mut CURRENT: bindings::task_struct = bindings::task_struct::empty();
pub mod bindings {
    #![allow(non_camel_case_types)]
    use super::*;
    pub struct drm_file { pub filp: *mut file }
    pub struct file(pub u32);
    pub struct task_struct {
        pub tgid: i32, pub start_boottime: u64, pub group_leader: *mut task_struct,
        pub mm: *mut c_void, pub files: *mut file,
    }
    impl task_struct {
        pub const fn empty() -> Self {
            Self { tgid: 0, start_boottime: 0, group_leader: ptr::null_mut(),
                   mm: ptr::null_mut(), files: ptr::null_mut() }
        }
    }
    pub unsafe fn rcu_read_lock() { assert!(!RCU.swap(true, Ordering::SeqCst)) }
    pub unsafe fn rcu_read_unlock() { assert!(RCU.swap(false, Ordering::SeqCst)) }
    pub unsafe fn iterate_fd(files: *mut file, _: u32,
        check: Option<unsafe extern "C" fn(*const c_void, *mut file, u32) -> i32>,
        target: *const c_void) -> i32 {
        assert!(!TASK_LOCK.swap(true, Ordering::SeqCst));
        let rc = unsafe { check.unwrap()(target, files, 42) };
        TASK_LOCK.store(false, Ordering::SeqCst);
        rc
    }
}
struct NodeLock;
impl NodeLock {
    fn uninterruptible() -> Self {
        assert!(!RCU.load(Ordering::SeqCst) && !TASK_LOCK.load(Ordering::SeqCst));
        assert!(!LOCKED.swap(true, Ordering::SeqCst));
        Self
    }
    fn state(&self) -> *mut c_void { ptr::dangling_mut::<u32>().cast() }
}
impl Drop for NodeLock {
    fn drop(&mut self) { assert!(LOCKED.swap(false, Ordering::SeqCst)) }
}
mod rmapi_node {
    use super::*;
    pub unsafe fn nv_rs_gpu_nice_drm_master(_: *mut u8, gpu: u32, pid:u32, start:u64) {
        assert!(LOCKED.load(Ordering::SeqCst));
        LOG.lock().unwrap().push((gpu,pid,start));
    }
}
unsafe fn apply(_: *mut c_void, drain:bool) { assert!(LOCKED.load(Ordering::SeqCst) && !drain) }
unsafe fn nv_rs_gpu_nice_has_tracked(_: *mut u8) -> bool { true }
fn nv_rs_gpu_nice_schedule_if_active(tracked:bool) {
    assert!(!LOCKED.load(Ordering::SeqCst) && tracked);
    QUEUED.store(true, Ordering::SeqCst);
}
#[unsafe(no_mangle)]
""" + function(nice, "nv_rs_gpu_nice_set_drm_master") + r"""
fn main() {
    use bindings::*;
    let mut root = file(0);
    let mut lease = file(1);
    let mut first = drm_file { filp: ptr::null_mut() };
    let mut second = drm_file { filp: &mut lease };
    let mut storage = std::mem::MaybeUninit::<master::Master>::uninit();
    let mut leader = task_struct::empty();
    leader.start_boottime = 500;
    unsafe {
        master::Master::init(storage.as_mut_ptr(), 3);
        let master = storage.assume_init_ref();
        CURRENT.group_leader = &mut leader;
        CURRENT.tgid = 17;
        CURRENT.start_boottime = 800;
        CURRENT.mm = ptr::dangling_mut::<u8>().cast();
        CURRENT.files = &mut root;
        master.set(&mut first);
        master.record_commit(); // still opening
        first.filp = &mut root;
        CURRENT.files = &mut lease;
        master.record_commit(); // lessee
        assert!(LOG.lock().unwrap().is_empty());
        CURRENT.files = &mut root;
        master.record_commit();
        master.record_commit(); // unchanged: no second notification
        assert!(QUEUED.load(Ordering::SeqCst));
        (*CURRENT.group_leader).start_boottime = 600;
        master.record_commit(); // reused TGID
        master.set(&mut second); // revoke first
        master.record_commit(); // stale root
        CURRENT.files = &mut lease;
        master.record_commit();
        assert!(!master.release(&mut first)); // stale drop
        assert!(master.release(&mut second));
        master.record_commit(); // shutdown cannot boost the former owner
        master.set(&mut second);
        master.record_commit();
        master.retire();
        master.set(&mut second);
        master.record_commit(); // unplugged
        STOPPING.store(true, Ordering::SeqCst);
        nv_rs_gpu_nice_set_drm_master(3, None);
        assert_eq!(*LOG.lock().unwrap(), [(3,17,500),(3,17,600),(3,0,0),
            (3,17,600),(3,0,0),(3,17,600),(3,0,0)]);
        storage.assume_init_drop();
    }
}
""", "drm_master_lifecycle (verified root and RM priority)")

    def test_master_permission_checks(self):
        src = (KERNEL / "nvidia-drm/drm_ioctls_native.rs").read_text()
        self.assertIn("b::drm_ioctl_flags_DRM_MASTER", src)
        self.assertGreaterEqual(src.count("        MASTER,"), 2)

    def test_firmware_handoff_needs_a_connector(self):
        src = (KERNEL / "nvidia-drm/drm_registry_native.rs").read_text()
        handoff = src.index("d::aperture_remove_conflicting_pci_devices")
        setup = src.index("atomic::setup_kms_objects")
        self.assertLess(setup, handoff)
        self.assertIn("(*device).connectors != 0", src[setup:handoff])
        self.assertLess(handoff, src.index("b::drm_dev_register"))

    def test_physical_displays_without_channels_have_no_virtual_fallback(self):
        path = KERNEL / "nvidia-modeset"
        src = (path / "modeset_connectors_native.rs").read_text()
        abi = (path / "modeset_connector_abi.rs").read_text()
        run_rust_case("""
#![allow(dead_code)]
use core::{ffi::c_void, ptr};
mod bindings { pub const EINVAL: i32 = 22; pub const ENODATA: i32 = 61; pub const ENOMEM: i32 = 12;
    pub unsafe fn msleep(_: u32) { panic!("unexpected retry"); }
}
mod connector {
""" + abi + """
}
use connector::*;
""" + src[src.index("const EINVAL"):src.index("#[path")] + src[
            src.index("impl Connector"):src.index('unsafe extern "C" {')
        ] + """
unsafe fn kms_rm_control(client: u32, _: u32, cmd: u32, data: *mut c_void, _: u32) -> u32 {
    if cmd == GET_SUPPORTED {
        unsafe { data.cast::<u32>().add(1).write(client) };
    }
    0
}
unsafe fn nv_rs_modeset_virtual_display() -> bool { true }
""" + src[src.index("fn control<T>"):src.index("#[no_mangle]")] + "unsafe " + function(
            src, "kms_query_connectors_native"
        ) + """
fn main() {
    for (mask, ready, expected, real) in [(0x2000,false,0,true), (0,false,1,false),
                                         (0x2000,true,1,true), (0,true,1,false)] {
        let mut count = 9;
        let mut physical = !real;
        let mut out = Connector::default();
        let rc = unsafe { kms_query_connectors_native(mask, 1, 1, 4, true, ready,
            &mut physical, &mut out, 1, &mut count) };
        assert_eq!((rc, count, physical), (0, expected, real));
        assert_eq!(out.dpy_id, if expected == 0 { 0 } else { mask.max(1) });
    }
}
""", "drm_master_lifecycle (physical connectors)")

    def test_full_cursor_commit_waits_for_flip(self):
        src = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        body = function(src, "commit_topology")
        guard = body.index("if !(*state).async_update()")
        clear = body.index("set_legacy_cursor_update(false)")
        self.assertLess(guard, clear)
        self.assertLess(clear, body.index("drm_atomic_helper_commit("))

    def test_render_node_only_for_bound_gpu_when_modeset_disabled(self):
        registry = (KERNEL / "nvidia-drm/drm_registry_native.rs").read_text()
        backend = (KERNEL / "nvidia-modeset/modeset_backend_native.rs").read_text()
        run_rust_case(r"""
extern crate self as kernel;
use std::{cell::UnsafeCell, ffi::c_void, ptr, sync::atomic::{AtomicBool, AtomicI32, Ordering::*}};
macro_rules! pr_warn { ($($t:tt)*) => { assert!(format!($($t)*).contains("render node")) } }
pub(crate) use pr_warn;
const GPU: u32 = 0x10de0005;
static MODESET: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicI32 = AtomicI32::new(0);
static CORE: AtomicI32 = AtomicI32::new(0);
static GET_CAPS: AtomicI32 = AtomicI32::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
fn nv_rs_drm_modeset_enabled() -> bool { MODESET.load(Relaxed) }
mod bindings { pub const ENODEV: u32 = 19; }
struct GpuCaps { os_device_ptr: *mut c_void }
struct Device { gpu_id: u32, kms: *mut c_void, caps: GpuCaps }
struct Display { gpu_id: u32 }
struct KmsDevice {
    display: Display,
    removing: UnsafeCell<bool>,
    next: UnsafeCell<*mut KmsDevice>,
}
static mut OPEN_DEVICES: *mut KmsDevice = ptr::null_mut();
static OPEN_LOCK: u8 = 0;
struct Opaque;
impl Opaque { fn cast_into(p: *const u8) -> *const u8 { p } }
struct Guard;
impl Guard {
    fn lock(p: *const u8) -> Self {
        assert_eq!(p, &raw const OPEN_LOCK);
        assert!(!LOCKED.swap(true, Relaxed)); Self
    }
}
impl Drop for Guard { fn drop(&mut self) { assert!(LOCKED.swap(false, Relaxed)); } }
fn nv_rs_modeset_query_bound_gpu_caps(gpu: u32, out: &mut GpuCaps) -> i32 {
    assert_eq!(gpu, GPU);
    assert!(!LOCKED.load(Relaxed));
    match CORE.load(Relaxed) {
        0 => { out.os_device_ptr = ptr::dangling_mut(); 0 }
        1 => { out.os_device_ptr = ptr::null_mut(); 0 } // placeholder
        -19 => -19, // unbound or removal started before modeset callback
        _ => panic!("unexpected query"),
    }
}
struct Ops {
    open_device: unsafe fn(u32, *mut *mut c_void) -> i32,
    get_gpu_caps: unsafe fn(*mut c_void, *mut GpuCaps) -> i32,
    query_bound_gpu: fn(u32, &mut GpuCaps) -> i32,
}
fn ops() -> Ops {
    Ops {
        open_device: |gpu, out| {
            assert_eq!(gpu, GPU);
            // SAFETY: open_kms passes exclusive, writable output storage.
            unsafe { out.write(ptr::dangling_mut()) };
            OPEN.load(Relaxed)
        },
        get_gpu_caps: |kms, _| { assert!(!kms.is_null()); GET_CAPS.load(Relaxed) },
        query_bound_gpu,
    }
}
""" + function(backend, "query_bound_gpu") + "\n" + function(registry, "open_kms") + r"""
fn main() {
    let mut device = Device { gpu_id: GPU, kms: ptr::null_mut(),
                              caps: GpuCaps { os_device_ptr: ptr::null_mut() } };
    let mut kms = KmsDevice { display: Display { gpu_id: GPU }, removing: UnsafeCell::new(false),
                              next: UnsafeCell::new(ptr::null_mut()) };
    // SAFETY: This single-threaded fixture keeps kms alive for all lookups.
    unsafe { OPEN_DEVICES = &raw mut kms };
    for err in [-19, -5, -16, -12] {
        OPEN.store(err, Relaxed);
        CORE.store(0, Relaxed);
        assert_eq!(open_kms(&mut device), Ok(()));
        assert!(device.kms.is_null() && !device.caps.os_device_ptr.is_null());
        for state in [1, -19] {
            CORE.store(state, Relaxed);
            assert_eq!(open_kms(&mut device), Err(err));
            assert!(device.kms.is_null());
        }
        CORE.store(2, Relaxed);
        *kms.removing.get_mut() = true;
        assert_eq!(open_kms(&mut device), Err(err));
        *kms.removing.get_mut() = false;
        MODESET.store(true, Relaxed);
        assert_eq!(open_kms(&mut device), Err(err));
        MODESET.store(false, Relaxed);
    }
    OPEN.store(0, Relaxed);
    GET_CAPS.store(-5, Relaxed);
    assert_eq!(open_kms(&mut device), Err(-5));
    assert!(!device.kms.is_null()); // free_device owns the successful open
    GET_CAPS.store(0, Relaxed);
    assert_eq!(open_kms(&mut device), Ok(()));
}
""", "drm_render_node_without_kms")
