# SPDX-License-Identifier: MIT
"""Exercise the actual Rust trace exports through the shared typed declarations."""
import re
import unittest

from native_fixture import KERNEL, run_rust_case


TYPES = KERNEL / "common/trace.rs"
PRODUCER = KERNEL / "nvidia/trace_native.rs"


class NvRsTraceTests(unittest.TestCase):
    def test_trace_symbol_and_enum_parity(self):
        exports = (KERNEL / "nvidia/modeset_exports.rs").read_text()
        definitions = set(re.findall(r"^pub fn (nv_rs_trace_\w+)\(", PRODUCER.read_text(), re.M))
        self.assertEqual(len(definitions), 4)
        self.assertEqual(definitions, set(re.findall(r'link_name = "(nv_rs_trace_\w+)"', TYPES.read_text())))
        self.assertEqual(definitions, set(re.findall(r"export_modeset_symbol!\((nv_rs_trace_\w+)\)", exports)))
        events = (KERNEL / "nvidia/trace_events.rs").read_text()
        for kind, event in [("Sem", "semsurf"), ("Flip", "kms_flip")]:
            variants = TYPES.read_text().split(f"enum {kind} {{", 1)[1].split("}", 1)[0]
            names = [re.sub(r"(?<!^)([A-Z])", r"_\1", v).lower() for v in re.findall(r"(\w+),", variants)]
            printer = events.split(f"event!({event},", 1)[1].split(");", 1)[0]
            labels = re.findall(r'(\d+)\s*=>\s*c"(\w+)"', printer)
            self.assertEqual([(int(n), label) for n, label in labels], list(enumerate(names)))

    def test_native_producers_with_and_without_tracing(self):
        # Leave the real producers and shared symbol declarations intact.
        # Replace only the Linux trace buffers with observable typed sinks.
        producer = PRODUCER.read_text().split('#[path = "trace_events.rs"]', 1)[0]
        producer = producer.replace("#[no_mangle]", "#[unsafe(no_mangle)]")
        program = f'#[path = "{TYPES}"] mod trace;\nmod producer {{\n' + producer + r"""
mod events {
    pub mod semsurf {
        pub fn emit(kind: u32, obj: u64, index: u64, a: u64, b: u64, status: i32) {
            assert_eq!((kind, obj, index, a, b, status), (5, u64::MAX, 1 << 37, 11, 23, -110));
            crate::note(1);
        }
    }
    pub mod kms_flip {
        pub fn emit(kind: u32, head: u32, a: u64, b: u64, status: i32) {
            assert_eq!((kind, head, a, b, status), (2, 3, 1 << 52, 31, -5));
            crate::note(2);
        }
    }
    pub mod fail {
        pub fn emit(module: [u8; 24], func: [u8; 24], value: i64, budget: u32) {
            let name = |v: [u8; 24]| String::from_utf8(v.to_vec()).unwrap().trim_end_matches('\0').to_owned();
            match value {
                -110 => {
                    assert_eq!(name(module), "nvidia_rs_drm");
                    assert_eq!(name(func), "force_complete");
                    assert_eq!(budget, 501);
                    crate::note(4);
                }
                -16 => {
                    assert_eq!(name(module), "nvidia_rs_modeset");
                    assert_eq!(name(func), "window_idle");
                    assert_eq!(budget, 71);
                    crate::note(8);
                }
                _ => panic!("unexpected failure"),
            }
        }
    }
    pub mod rm_op {
        pub fn emit(client: u32, escape: u32, id: u32, status: u32) {
            assert_eq!((client, escape, id, status), (9, 0x2a, 0x215, 0x56));
            crate::note(16);
        }
    }
}
}
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
static SEEN: AtomicU32 = AtomicU32::new(0);
#[cfg(CONFIG_EVENT_TRACING)]
fn note(bit: u32) { assert_eq!(SEEN.fetch_or(bit, Relaxed) & bit, 0); }
fn main() {
    let mut count = 0;
    trace::semsurf(trace::Sem::FenceTimeout, u64::MAX, 1 << 37, 11, 23, -110);
    trace::flip(trace::Flip::Fail, 3, 1 << 52, 31, -5);
    trace::timeout(-110, { count += 1; 500 + count });
    trace::failure(trace::Failure::WindowIdle, -16, 71);
    producer::rm_op(9, 0x2a, 0x215, 0x56);
    assert_eq!(count, 1);
    assert_eq!(SEEN.load(Relaxed), if cfg!(CONFIG_EVENT_TRACING) { 31 } else { 0 });
}
"""
        for cfg in [(), ("CONFIG_EVENT_TRACING",)]:
            with self.subTest(cfg=cfg):
                run_rust_case(program, "nv_rs_trace", cfg=cfg)
