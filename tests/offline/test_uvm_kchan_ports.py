"""Every UVM kernel channel push port has its own Rust producer mutex."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def rust_max_gpus():
    text = (ROOT / "src/nvidia/kernel/ga10x.rs").read_text()
    match = re.search(r"pub\(crate\) const MAX_GPUS: usize = (\d+);", text)
    if match is None:
        raise AssertionError("MAX_GPUS not found in ga10x.rs")
    return int(match.group(1))


def rust_ports_sized_by_max_gpus():
    text = (ROOT / "src/nvidia/kernel/uvm_kchan.rs").read_text()
    return "static PORTS: [Port; MAX_GPUS] = [EMPTY_PORT; MAX_GPUS];" in text


def producer_mutexes():
    text = (ROOT / "src/nvidia/kernel/uvm_kchan.rs").read_text()
    table = re.search(r"port_locks!\((.*?)\);", text, re.DOTALL)
    if table is None:
        raise AssertionError("kernel port mutex list missing")
    return [(int(i), name) for i, name in re.findall(r"(\d+)\s*=>\s*(\w+)", table.group(1))]


class UvmKchanPorts(unittest.TestCase):
    def test_every_port_has_one_mutex(self):
        self.assertTrue(rust_ports_sized_by_max_gpus(), "PORTS is no longer sized by MAX_GPUS")
        entries = producer_mutexes()
        self.assertEqual(sorted(i for i, _ in entries), list(range(rust_max_gpus())))
        self.assertEqual(len({name for _, name in entries}), len(entries), "a mutex is listed twice")


if __name__ == "__main__":
    unittest.main()
