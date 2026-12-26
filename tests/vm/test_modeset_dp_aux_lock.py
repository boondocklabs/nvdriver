"""Test the native per-output AUX locks and deferred IRQ ownership."""
from pathlib import Path
import subprocess
import tempfile
import unittest

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

MODESET = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset"


class DpAuxLockTests(unittest.TestCase):
    def test_sequences_hold_one_output(self):
        source = (MODESET / "modeset_display_session_native.rs").read_text()
        start = source.index("fn aux_index(")
        # Keep this mock independent of the MMIO layout of adjacent methods.
        helper = source[start:source.index("impl Display {", start)]
        lock = source.index("    pub(super) fn with_aux", start)
        end = source.index("\n    }", lock) + len("\n    }")
        fixture = """
use core::sync::atomic::{AtomicBool, Ordering};
struct Lock(AtomicBool);
impl Lock {
    fn get(&self) -> *mut AtomicBool { core::ptr::from_ref(&self.0).cast_mut() }
}
struct Display { aux: [Lock; 32] }
mod bindings {
    use super::*;
    #[allow(non_camel_case_types)]
    pub type mutex = AtomicBool;
    pub unsafe fn mutex_lock(lock: *mut mutex) {
        assert!(!unsafe { &*lock }.swap(true, Ordering::Acquire));
    }
    pub unsafe fn mutex_unlock(lock: *mut mutex) {
        assert!(unsafe { &*lock }.swap(false, Ordering::Release));
    }
}
""" + helper + "impl Display {\n" + source[lock:end].replace("pub(super) fn", "fn") + """
}
fn main() {
    let d = Display { aux: [const { Lock(AtomicBool::new(false)) }; 32] };
    for i in 0..32 {
        d.with_aux(1 << i, || {
            assert!(d.aux[i].0.load(Ordering::Relaxed));
            d.with_aux(1 << ((i+1)%32), || {});
            assert!(d.aux[i].0.load(Ordering::Relaxed));
        });
        assert!(!d.aux[i].0.load(Ordering::Relaxed));
    }
    assert_eq!(aux_index(0), 0);
    assert_eq!(aux_index(0x2800), 11);
}
"""
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "aux"
            subprocess.run(["rustc", "--edition=2024", "-", "-o", binary],
                           input=fixture, check=True, text=True)
            run_probe(binary, "modeset_dp_aux_lock", cwd=tmp, timeout=10)
        backend = (MODESET / "modeset_backend_native.rs").read_text()
        self.assertIn("display.with_aux(c.dpy_id, || super::pushbuffer::probe_sink(", backend)
        self.assertIn("display.with_aux(id, || unsafe {\n        kms_get_edid_native(", backend)

    def test_close_joins_hotplug_before_free(self):
        src = (MODESET / "modeset_vblank_native.rs").read_text()
        irq = src.split("fn hotplug_irq(", 1)[1].split("fn hotplug_worker(", 1)[0]
        self.assertNotIn("notify_hotplug(", irq)
        self.assertLess(irq.index("hotplug_mask.fetch_or"), irq.index("queue_work_on"))
        self.assertIn("system_freezable_wq", irq)
        close = src.split("fn kms_vblank_destroy(", 1)[1]
        slot = close.index("state.hotplug_irq.load(")
        cancel = close.index("bindings::cancel_work_sync(")
        self.assertLess(close.index("nv_rs_modeset_unregister_irq_callback(", slot), cancel)
        self.assertLess(cancel, close.index("KBox::from_raw(raw)"))


if __name__ == "__main__":
    unittest.main()
