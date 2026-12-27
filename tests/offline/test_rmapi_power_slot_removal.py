"""Check telemetry ownership, minor retirement and stale ioctl generations."""

from pathlib import Path
import unittest

if __package__:
    from .native_fixture import KERNEL, function, run_rust
else:
    from native_fixture import KERNEL, function, run_rust


class PowerSlotRemovalTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.native = KERNEL / "nvidia"
        cls.driver = KERNEL.parent / "src/nvidia/kernel"
        cls.owner = (cls.native / "rmapi_pci_node.rs").read_text()
        cls.ioctl = (cls.native / "rmapi_ioctl_native.rs").read_text()

    def ordered(self, body, *steps):
        offset = 0
        for step in steps:
            index = body.find(step, offset)
            self.assertGreaterEqual(index, 0, f"expected {step!r} after position {offset}")
            offset = index + len(step)

    def test_platform_removal_releases_under_lock_after_draining_starts(self):
        platform = function(self.owner, "nv_rs_rmapi_platform_remove")
        self.assertIn("remove_gpu(&PLATFORM_ADDRESS, device, true)", platform)
        remove = function(self.owner, "remove_gpu")
        self.ordered(remove, "address.remove(&lock)", "Retiring::take(minor, &lock)",
                     "retiring.join_runtime(device)", "unmap_device_dma(device)", "retiring.deregister()")
        join = function(self.owner, "join_runtime", "    ")
        self.ordered(join, "prepare_to_wait_event(", "runtime_start_users.load(Ordering::Acquire) == 0",
                     "finish_wait(", "runtime::drain_before_remove", "if error != 0")
        self.assertNotIn("release_gpu_telemetry", join)
        release = function(self.owner, "release_minor", "    ")
        self.ordered(release, "NodeLock::uninterruptible()", "release_gpu_telemetry((*self.node).gpu_id)",
                     "RESERVED.fetch_and(")
        self.assertEqual(release.count("release_gpu_telemetry("), 1)

    def test_pci_removal_releases_once_after_the_final_join(self):
        remove = function((self.native / "pci_driver_native.rs").read_text(), "remove")
        self.ordered(remove, "remove_pci_node(pdev)", "nv_rs_gpu_owner_remove(owner.cast())",
                     "if let Some(gpu_id) = unpublished", "release_unpublished_telemetry(gpu_id)")
        self.assertEqual(remove.count("release_unpublished_telemetry("), 1)
        owner = function((self.native / "gpu_owner_native.rs").read_text(), "nv_rs_gpu_owner_remove")
        self.ordered(owner, "runtime::drain_before_remove(owner)", "nv_rs_gpu_mark_removed(")
        self.ordered(function(self.owner, "remove_pci_node"), "remove_gpu(", "(!retired).then(")
        self.ordered(function(self.owner, "release_unpublished_telemetry"),
                     "NodeLock::uninterruptible()", "if !reserved_gpu_id(&lock, gpu_id)",
                     "release_gpu_telemetry(gpu_id)")

    def test_failed_add_joins_the_owner_before_freeing_the_minor(self):
        add = function(self.owner, "add_gpu")
        self.ordered(add, "address.remove(&lock)", "return ENOSPC", "RESERVED.fetch_or(",
                     "publish(", "drop(lock)", "misc_register(", "if status != 0",
                     "NodeLock::uninterruptible()", "Retiring::take(", "address.remove(&lock)",
                     "drop(lock)", "retiring.join_runtime(registration.device)",
                     "retiring.release_minor()", "return status")
        self.assertNotIn("release_gpu_telemetry(", add)
        self.assertEqual(add.count("address.remove(&lock)"), 2)

    def test_live_state_releases_with_power_slot_not_inforom_remove(self):
        inforom = (self.driver / "rmapi_inforom.rs").read_text()
        self.assertNotIn("release_live_state", function(inforom, "retire_inforom"))
        node = (self.driver / "rmapi_node.rs").read_text()
        self.ordered(function(node, "release_gpu_telemetry"),
                     "release_live_state(gpu_id)", "reset_gpu_power_limit_slot(gpu_id)")
        self.ordered(function(node, "reset_gpu_power_limit_slot"),
                     "power_limit_slot(gpu_id, false)", "slot.gpu_id.store(0, Ordering::Release)")
        self.assertEqual(node.count("release_live_state("), 2)
        remove = function(node, "nv_rs_rmapi_gpu_remove")
        self.assertNotIn("reset_gpu_power_limit_slot(", remove)
        self.assertNotIn("release_gpu_telemetry(", remove.replace(
            "#[cfg(nv_rs_edu_guest)]\n        release_gpu_telemetry(gpu_id);", ""))

    def test_minor_stays_reserved_until_drain_and_teardown_finish(self):
        add = function(self.owner, "add_gpu")
        self.ordered(add, "NodeLock::uninterruptible()", "reserved_gpu_id(&lock, address.id())",
                     "register_gpu(", "RESERVED.load(", "RESERVED.fetch_or(", "publish(", "drop(lock)")
        take = function(self.owner, "take", "    ")
        self.ordered(take, "minor as usize >= MAX_GPUS", "if !(*node).live", "(*node).live = false",
                     "nv_rs_gpu_slot_deactivate(minor)")
        self.assertNotIn("RESERVED.fetch_and(", take)
        teardown = function(self.owner, "deregister", "    ")
        self.ordered(teardown, "proc_remove(", "device_destroy(", "misc_deregister(", "self.release_minor()")
        self.assertEqual(self.owner.count("RESERVED.fetch_and("), 1)

    def test_stale_generation_escapes_do_not_touch_reused_minor(self):
        direct = function(self.ioctl, "direct")
        for name in ("query_interrupt", "set_numa"):
            self.assertIn(f"{name}((*context).gpu, (*context).generation, top)", direct)
        handlers = [function(self.ioctl, name) for name in ("matching_slot", "query_interrupt", "set_numa")]
        handlers.extend(function(self.owner, name) for name in ("reserved_gpu_id", "release_unpublished_telemetry"))
        fixture = Path(__file__).with_suffix(".rs").read_text()
        run_rust(fixture.replace("// PRODUCTION", "\n".join(handlers)), cfg=("nv_rs_unified",))
