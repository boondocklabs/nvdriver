"""The Rust session retains RM's display instance pointer across close and reopen."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class DisplayInstanceMemory(unittest.TestCase):
    def test_rm_owns_instance_memory_until_channels_are_gone(self):
        source = (KERNEL / "nvidia-modeset/modeset_display_session_native.rs").read_text()
        aperture = next(line for line in source.splitlines() if line.startswith("const CORE_MMIO_OFFSET:"))
        run_rust_case(aperture + "\n" + function(source, "kms_display_close") + r"""
use std::{ptr, sync::Mutex, ffi::c_void};

static LOG: Mutex<Vec<u32>> = Mutex::new(Vec::new());
struct Dma { owner: *mut c_void }
struct Notifier { context: u32, buffer: Dma }
struct Display {
    identity: (u32,u64), aux: [std::cell::UnsafeCell<u8>; 1], gpu_id: u32, bar: *mut c_void, h_client: u32, rm_open: bool,
    core_pb: Dma, core_notifier: Dma, win_pb: [Dma; 1], crc_notifiers: [Notifier; 1],
}
mod bindings {
    pub unsafe fn mutex_destroy(_: *mut u8) {}
    pub unsafe fn iounmap(_: *mut std::ffi::c_void) { super::LOG.lock().unwrap().push(1); }
}
static CONFIRMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
unsafe fn kms_rm_free(client: u32, parent: u32, handle: u32) -> bool {
    assert_eq!((client, parent, handle), (8, 0, 8));
    LOG.lock().unwrap().push(2);
    CONFIRMED.load(std::sync::atomic::Ordering::Relaxed)
}
unsafe fn nv_rs_modeset_release_client(gpu: u32, client: u32, identity: (u32,u64)) {
    assert_eq!(identity,(3,4));
    assert_eq!((gpu,client),(7,8));
    LOG.lock().unwrap().push(5);
}
unsafe fn nv_rs_modeset_park_dma(client: u32, identity:(u32,u64), owner: *mut c_void) {
    assert_eq!(identity,(3,4));
    assert!(client == 8 && !owner.is_null());
    LOG.lock().unwrap().push(6);
}
unsafe fn nv_rs_modeset_dma_free(buffer: &mut Dma) {
    LOG.lock().unwrap().push(3);
    buffer.owner = ptr::null_mut();
}
unsafe fn nv_rs_modeset_close_gpu(gpu: u32, _: *mut c_void) {
    assert_eq!(gpu, 7);
    LOG.lock().unwrap().push(4);
}
fn main() {
    assert!(CORE_MMIO_OFFSET > 0x610014);
    let dma = || Dma { owner: ptr::dangling_mut() };
    for confirmed in [true, false, true] {
        CONFIRMED.store(confirmed, std::sync::atomic::Ordering::Relaxed);
        let mut display = Display {
            identity: (3,4), aux: [std::cell::UnsafeCell::new(0)], gpu_id: 7, bar: ptr::dangling_mut(), h_client: 8, rm_open: true,
            core_pb: dma(), core_notifier: dma(), win_pb: [dma()],
            crc_notifiers: [Notifier { context: 9, buffer: dma() }],
        };
        kms_display_close(&mut display);
        kms_display_close(&mut display);
        assert_eq!(display.crc_notifiers[0].context, 0);
        let expected = if confirmed {vec![1,2,5,3,3,3,3,4]} else {vec![1,2,6,6,6,6,4]};
        assert_eq!(std::mem::take(&mut *LOG.lock().unwrap()), expected);
    }
}
""", "modeset_rm_owns_instance_memory_until_channels_are_gone")
