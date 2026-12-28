"""Run the Rust stock UVM registration probe with simulated device access."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from native_fixture import function

SOURCE = Path(__file__).resolve().parents[2] / "tools/stock_uvm_register_probe.rs"

MOCK = r"""
#[derive(Default)]
struct Counts {
    rm_frees: u32,
    inits: u32,
    regs: u32,
    unregs: u32,
    uuid: [u8; 16],
}
thread_local! { static COUNTS: std::cell::RefCell<Counts> = Default::default(); }

fn setting(name: &str) -> u32 {
    let value = env::var(name).unwrap_or_else(|_| "0".into());
    match value.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16).unwrap(),
        None => value.parse().unwrap(),
    }
}

fn open(path: &Path, exit: u8) -> Result<File, u8> {
    match path.to_str().unwrap() {
        "/dev/nvidiactl" | "/dev/nvidia0" => (),
        "/dev/stock-nvidia-uvm" | "/dev/custom-uvm" => {
            if setting("FAIL_OPEN_UVM") != 0 { return Err(exit); }
        }
        other => panic!("unexpected path {other}"),
    }
    Ok(File::open("/dev/null").unwrap())
}

unsafe fn request<T: std::any::Any>(_: &File, command: c_ulong, value: &mut T) -> (i32, i32) {
    let arg = value as &mut dyn std::any::Any;
    COUNTS.with_borrow_mut(|calls| {
        match command {
            RM_ALLOC => {
                let p = arg.downcast_mut::<RmAlloc>().unwrap();
                if setting("FAIL_RM_ALLOC_CLASS") == p.class {
                    if setting("FAIL_RM_ALLOC_IOCTL") != 0 { return (-1, 5); }
                    p.status = 0x1f;
                } else if p.class == 0x41 {
                    p.object = 0xc1d0_0001;
                }
            }
            RM_CONTROL => {
                let p = arg.downcast_mut::<RmControl>().unwrap();
                assert_eq!((p.command, p.params_size), (0x2080_014a, size_of::<Gid>() as u32));
                if setting("FAIL_GID_IOCTL") != 0 { return (-1, 5); }
                p.status = setting("FAIL_GID_STATUS");
                // gpu_uuid borrows its Gid for the duration of this synchronous call.
                let gid = unsafe { &mut *std::ptr::with_exposed_provenance_mut::<Gid>(p.params as usize) };
                let data: &[u8] = match env::var("GID_MODE").as_deref() {
                    Ok("bad") => b"GPU-1234-truncated",
                    Ok("binary") => &[0xa0,0xa1,0xa2,0xa3,0xa4,0xa5,0xa6,0xa7,
                                      0xa8,0xa9,0xaa,0xab,0xac,0xad,0xae,0xaf],
                    _ => b"GPU-01020304-0506-0708-090a-0b0c0d0e0f10\0",
                };
                gid.data[..data.len()].copy_from_slice(data);
                gid.length = data.len() as u32;
            }
            RM_FREE => {
                let p = arg.downcast_mut::<RmFree>().unwrap();
                assert_eq!([p.root, p.parent, p.object], [0xc1d0_0001; 3]);
                calls.rm_frees += 1;
                if setting("FAIL_RM_FREE_IOCTL") != 0 { return (-1, 5); }
                p.status = setting("FAIL_RM_FREE_STATUS");
            }
            UVM_INITIALIZE => {
                calls.inits += 1;
                arg.downcast_mut::<UvmInit>().unwrap().status = setting("FAIL_UVM_INIT_STATUS");
            }
            UVM_REGISTER_GPU => {
                calls.regs += 1;
                let p = arg.downcast_mut::<UvmRegister>().unwrap();
                calls.uuid = p.uuid;
                p.status = setting("FAIL_UVM_REG_STATUS");
            }
            UVM_UNREGISTER_GPU => {
                calls.unregs += 1;
                let p = arg.downcast_mut::<UvmUnregister>().unwrap();
                assert_eq!(p.uuid, calls.uuid);
                p.status = setting("FAIL_UVM_UNREG_STATUS");
            }
            _ => panic!("unexpected command {command:#x}"),
        }
        (0, 0)
    })
}

fn main() -> std::process::ExitCode {
    let exit = probe_main();
    COUNTS.with_borrow(|c| {
        eprintln!("MOCK_UVM rm_frees={} inits={} regs={} unregs={} uuid={:032x}",
                  c.rm_frees, c.inits, c.regs, c.unregs, u128::from_be_bytes(c.uuid));
    });
    exit
}
"""


def _build_probe(tmpdir: Path) -> Path:
    source = SOURCE.read_text()
    # Replace only the two system boundaries. Keep CLI, UUID parsing and all
    # request construction and cleanup in the production Rust implementation.
    start = source.index("unsafe fn request<")
    source = source[:start] + source[source.index("fn rm_alloc<", start):]
    source = source.replace(function(source, "open"), "")
    source = source.replace("fn main()", "fn probe_main()")
    probe = tmpdir / "stock_uvm_register_probe.rs"
    probe.write_text("#![allow(unused_imports, dead_code)]\n" + source + MOCK)
    binary = probe.with_suffix("")
    subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2024", probe, "-o", binary],
                   check=True, timeout=60)
    return binary


class StockUvmRegisterProbeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._tmpdir = tempfile.TemporaryDirectory(prefix="nvdriver-uvm-reg-probe-")
        cls.addClassCleanup(cls._tmpdir.cleanup)
        cls.exe = _build_probe(Path(cls._tmpdir.name))

    def _run(self, *args: str, extra_env=None):
        env = dict(os.environ)
        if extra_env:
            env.update(extra_env)
        return subprocess.run(
            [str(self.exe), *args],
            capture_output=True,
            text=True,
            env=env,
            check=False,
            timeout=30,
        )

    def _counters(self, stderr: str) -> dict[str, str]:
        for line in stderr.splitlines():
            if line.startswith("MOCK_UVM "):
                return dict(item.split("=", 1) for item in line.split()[1:])
        self.fail(f"missing MOCK_UVM in stderr: {stderr!r}")

    def test_ascii_and_binary_uuid_round_trip(self) -> None:
        for mode, want_uuid in (
            ("ascii", "0102030405060708090a0b0c0d0e0f10"),
            ("binary", "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf"),
        ):
            with self.subTest(mode=mode):
                res = self._run("/dev/custom-uvm", extra_env={"GID_MODE": mode})
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertIn(f"GPU0 UUID (bin): {want_uuid}", res.stdout)
                c = self._counters(res.stderr)
                self.assertEqual(c["rm_frees"], "1")
                self.assertEqual(c["inits"], "1")
                self.assertEqual(c["regs"], "1")
                self.assertEqual(c["unregs"], "1")
                self.assertEqual(c["uuid"], want_uuid)

    def test_early_failures_still_free_rm_client(self) -> None:
        cases = (
            ({"FAIL_RM_ALLOC_CLASS": "0x0041"}, 2, "0", "0", "0", "0"),
            ({"FAIL_RM_ALLOC_CLASS": "0x0041", "FAIL_RM_ALLOC_IOCTL": "1"}, 2, "0", "0", "0", "0"),
            ({"FAIL_RM_ALLOC_CLASS": "0x0080"}, 3, "1", "0", "0", "0"),
            ({"FAIL_RM_ALLOC_CLASS": "0x2080"}, 4, "1", "0", "0", "0"),
            ({"FAIL_GID_IOCTL": "1"}, 5, "1", "0", "0", "0"),
            ({"FAIL_GID_STATUS": "0x1f"}, 5, "1", "0", "0", "0"),
            ({"GID_MODE": "bad"}, 5, "1", "0", "0", "0"),
            ({"FAIL_OPEN_UVM": "1"}, 6, "1", "0", "0", "0"),
            ({"FAIL_UVM_INIT_STATUS": "1"}, 7, "1", "1", "0", "0"),
            ({"FAIL_UVM_REG_STATUS": "2"}, 8, "1", "1", "1", "0"),
            ({"FAIL_UVM_UNREG_STATUS": "3"}, 9, "1", "1", "1", "1"),
        )
        for extra_env, want_rc, rm_frees, inits, regs, unregs in cases:
            with self.subTest(extra_env=extra_env):
                res = self._run(extra_env=extra_env)
                self.assertEqual(res.returncode, want_rc, res.stderr)
                c = self._counters(res.stderr)
                self.assertEqual(c["rm_frees"], rm_frees)
                self.assertEqual(c["inits"], inits)
                self.assertEqual(c["regs"], regs)
                self.assertEqual(c["unregs"], unregs)

    def test_rm_free_failure_returns_exit_10_and_preserves_earlier_error(self) -> None:
        for extra_env in (
            {"FAIL_RM_FREE_STATUS": "5"},
            {"FAIL_RM_FREE_IOCTL": "1"},
        ):
            with self.subTest(extra_env=extra_env):
                res = self._run(extra_env=extra_env)
                self.assertEqual(res.returncode, 10)
                self.assertIn("RM_FREE(", res.stderr)
                c = self._counters(res.stderr)
                self.assertEqual(c["rm_frees"], "1")

        # Earlier failure (exit 8) must be preserved even when RM_FREE also fails.
        for free_env in (
            {"FAIL_RM_FREE_STATUS": "5"},
            {"FAIL_RM_FREE_IOCTL": "1"},
        ):
            with self.subTest(preserved=free_env):
                env = {"FAIL_UVM_REG_STATUS": "2", **free_env}
                res = self._run(extra_env=env)
                self.assertEqual(res.returncode, 8, res.stderr)
                self.assertIn("RM_FREE(", res.stderr)
                c = self._counters(res.stderr)
                self.assertEqual(c["rm_frees"], "1")

    def test_empty_path_rejected_with_usage_exit_2(self) -> None:
        res = self._run("")
        self.assertEqual(res.returncode, 2)
        self.assertIn("usage:", res.stderr)


if __name__ == "__main__":
    unittest.main()
