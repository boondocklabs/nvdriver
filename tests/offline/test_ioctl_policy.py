"""Exercise the native ioctl envelope decoder used by both RM and diagnostic devices."""

import unittest

from native_fixture import KERNEL, run_rust_case


class IoctlPolicyHostTests(unittest.TestCase):
    def test_direct_requests_and_invalid_headers(self):
        self.run_policy(r"""
use std::mem::{offset_of, size_of};
fn main() {
    assert_eq!(size_of::<Request>(), 16);
    assert_eq!(offset_of!(Request, command), 0);
    assert_eq!(offset_of!(Request, size), 4);
    assert_eq!(offset_of!(Request, pointer), 8);
    let direct = |cmd, arg| Request::decode(cmd, arg, |_, _| panic!("unexpected copy"));
    // Bad magic takes precedence even when the direction also fails.
    for magic in [b'G', b'f', 0] {
        for dir in 0..=3 {
            assert_eq!(direct(ioctl(dir, magic, 42, 32), OUTER).err(), Some(-25));
        }
    }
    for dir in 0..3 {
        assert_eq!(direct(ioctl(dir, b'F', 42, 32), OUTER).err(), Some(-22));
    }
    for (cmd, size, arg) in [(0, 0, OUTER), (42, 32, OUTER), (43, 48, 0),
                             (210, 64, OUTER), (212, 64, OUTER), (255, 16383, OUTER)] {
        let req = direct(ioctl(3, b'F', cmd, size), arg).unwrap();
        assert_eq!((req.command, req.size, req.pointer), (cmd, size, arg));
    }
}
""")

    def test_transfer_copy_and_bounds(self):
        self.run_policy(r"""
fn main() {
    for size in [0, 15, 17, 32] {
        let invalid = ioctl(3, b'F', 211, size);
        assert_eq!(Request::decode(invalid, OUTER, |_, _| panic!("invalid header")).err(), Some(-22));
    }
    let xfer = ioctl(3, b'F', 211, 16);
    // A valid envelope always requires a copy before checking inner fields.
    assert_eq!(Request::decode(xfer, OUTER, |ptr, _| {
        assert_eq!(ptr, OUTER);
        false
    }).err(), Some(-14));
    let inner = 0x7f00_0000_2000u64;
    let decode = |cmd: u32, size: u32| Request::decode(xfer, OUTER, |ptr, dst| {
        assert_eq!(ptr, OUTER);
        dst[..4].copy_from_slice(&cmd.to_ne_bytes());
        dst[4..8].copy_from_slice(&size.to_ne_bytes());
        dst[8..].copy_from_slice(&inner.to_ne_bytes());
        true
    });
    for cmd in 0..=255 {
        for size in [0, 1, 16, 16_384] {
            let result = decode(cmd, size);
            if cmd == 211 {
                assert_eq!(result.err(), Some(-22));
            } else {
                let req = result.unwrap();
                assert_eq!((req.command, req.size, req.pointer), (cmd, size, inner));
            }
        }
    }
    for (cmd, size) in [(256, 16), (u32::MAX, 16), (42, 16_385), (42, u32::MAX)] {
        assert_eq!(decode(cmd, size).err(), Some(-22));
    }
}
""")

    def run_policy(self, program):
        source = KERNEL / "nvidia/ioctl_envelope.rs"
        run_rust_case(f'#[path = "{source}"] mod ioctl_envelope;\n' + r"""
use ioctl_envelope::Request;
const OUTER: u64 = 0x7fff_1234_5678;
fn ioctl(dir: u32, magic: u8, command: u32, size: u32) -> u32 {
    (dir << 30) | (size << 16) | (u32::from(magic) << 8) | command
}
""" + program, self._testMethodName)


if __name__ == "__main__":
    unittest.main()
