"""Exercise the production Rust timeline handlers with Linux reference-count doubles."""
import unittest

from native_fixture import KERNEL, run_rust_case


class SyncObject(unittest.TestCase):
    def test_handlers(self):
        source = (KERNEL / "nvidia-drm/drm_sync_native.rs").read_text()
        policy = KERNEL.parent / "src/nvidia/src/drm/mod.rs"
        program = (KERNEL.parent / "tests/offline/drm_syncobj.rs").read_text()
        program += f'\n#[path="{policy}"] mod policy;\n'
        program += source[source.index("struct FenceRef("):source.index("unsafe fn attach(")]
        program += source[source.index("struct FileDescriptor("):source.index('pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_create')]
        program += source[source.index("#[repr(C)]\nstruct ExportPoint"):source.index('pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_export_to_syncobj_point')]
        run_rust_case(program, "drm_syncobj_ioctls")

    def test_dispatch(self):
        source = (KERNEL / "nvidia-drm/drm_ioctls_native.rs").read_text()
        table = source.split("= Ioctls([")[1].split("]);")[0]
        commands = [entry.strip() for entry in table.replace("EMPTY,", "ioctl!(EMPTY),").split("ioctl!(")[1:]]
        for number, name in [(0x1d, "SEMSURF_EXPORT_TO_SYNCOBJ_POINT"), (0x1e, "SYNCOBJ_GET_SYNCFD")]:
            self.assertTrue(commands[number].startswith(hex(number)))
            self.assertIn('c"NVIDIA_' + name + '"', commands[number])
            self.assertIn('sync::nv_rs_ioctl_' + name.lower(), commands[number])
