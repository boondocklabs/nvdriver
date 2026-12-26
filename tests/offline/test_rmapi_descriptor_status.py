"""Classify failed descriptor pins before taking the RM node mutex."""
import unittest
from native_fixture import KERNEL, function, run_rust


class DescriptorStatus(unittest.TestCase):
    def test_one_io_vma_and_only_alloc_memory(self):
        src = (KERNEL / "nvidia/rmapi_pins.rs").read_text()
        run_rust("""
const PAGE_SIZE: usize = 4096;
const INVALID_ADDRESS: u32 = 0x1e;
mod b { pub const VM_IO: u64 = 1; pub const VM_PFNMAP: u64 = 2; }
mod kernel {
    macro_rules! current { () => { Task }; }
    pub(crate) use current;
}
struct Task;
impl Task {
    fn mm(&self) -> Option<Self> { Some(Task) }
    fn mmap_read_lock(&self) -> Self { Task }
    fn vma_lookup(&self, addr: usize) -> Option<Vma> {
        (addr >= 4096 && addr < 16384).then_some(Vma(addr / PAGE_SIZE))
    }
}
struct Vma(usize);
impl Vma {
    fn flags(&self) -> u64 { match self.0 { 1 => b::VM_IO, 2 => b::VM_PFNMAP, _ => 0 } }
    fn end(&self) -> usize { (self.0 + 1) * PAGE_SIZE }
}
""" + function(src, "descriptor_status") + """
fn main() {
    for address in [4096, 8192] {
        assert_eq!(descriptor_status(0x27, 0x1e, address, 1), 0x56);
        for count in [0, 2, u64::MAX] {
            assert_eq!(descriptor_status(0x27, 0x1e, address, count), 0x1e);
        }
        assert_eq!(descriptor_status(0x4a, 0x1e, address, 1), 0x1e);
        for other in [0, 0x51] {
            assert_eq!(descriptor_status(0x27, other, address, 1), other);
        }
    }
    for address in [0, 12288, 16384] {
        assert_eq!(descriptor_status(0x27, 0x1e, address, 1), 0x1e);
    }
}
""")


if __name__ == "__main__":
    unittest.main()
