#!/usr/bin/env python3
"""Offline unit and shim-build tests for tools/ioctl_capture/{nv_ioctl_capture.rs,replay_diff.py}."""

from __future__ import annotations

import io
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from collections import Counter
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "ioctl_capture"))

import replay_diff  # noqa: E402


def _group_capture_controls(json_path: Path) -> Counter[tuple[int, int, int]]:
    data = json.loads(json_path.read_text(encoding="utf-8"))
    counts: Counter[tuple[int, int, int]] = Counter()
    for steps in data["workloads"].values():
        for step in steps:
            if step.get("kind") == "control":
                counts[(int(step["cmd"]), int(step["size"]), int(step["status"]))] += 1
    return counts


def _diff_controls_tsv(json_path: Path, tsv_path: Path) -> list[str]:
    expected = _group_capture_controls(json_path)
    actual: dict[tuple[int, int, int], int] = {}
    mismatches: list[str] = []

    for lineno, raw in enumerate(tsv_path.read_text(encoding="utf-8").splitlines(), start=1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        cols = line.split("\t")
        if len(cols) != 4:
            mismatches.append(f"line {lineno}: expected 4 tab-separated columns, got {len(cols)}: {raw!r}")
            continue
        cmd = int(cols[0], 0)
        size = int(cols[1], 0)
        status = int(cols[2], 0)
        count = int(cols[3], 0)
        key = (cmd, size, status)
        if key in actual:
            mismatches.append(
                f"duplicate row at line {lineno}: cmd=0x{cmd:x} size={size} status=0x{status:x}"
            )
            continue
        actual[key] = count

    for key in sorted(set(expected) | set(actual)):
        exp_count = expected.get(key, 0)
        act_count = actual.get(key, 0)
        if exp_count != act_count:
            cmd, size, status = key
            mismatches.append(
                f"cmd=0x{cmd:x} size={size} status=0x{status:x}: expected count={exp_count}, actual count={act_count}"
            )
    return mismatches


def _make_rm_control_record(dev: str, cmd: int, size: int, status: int) -> dict:
    # NVOS54_PARAMETERS: hClient(0), hObject(4), cmd(8), flags(12), params(16..24), paramsSize(24), status(28)
    buf = struct.pack("<IIIIQII", 1, 2, cmd, 0, 0, size, status)
    req = (3 << 30) | (len(buf) << 16) | (0x46 << 8) | 0x2A
    return {
        "seq": 0,
        "tid": 1,
        "dev": dev,
        "request": hex(req),
        "nr": "0x2a",
        "rc": 0,
        "errno": 0,
        "in": buf.hex(),
        "out": buf.hex(),
    }


def _make_rm_alloc_48_record(dev: str, cls: int, size: int, status: int) -> dict:
    # NVOS64_PARAMETERS (48 bytes): hRoot, hParent, hNew, hClass, pAllocParms, pRights, paramsSize, flags, status, pad
    buf = struct.pack("<IIIIQQIIII", 1, 2, 3, cls, 0, 0, size, 0, status, 0)
    req = (3 << 30) | (len(buf) << 16) | (0x46 << 8) | 0x2B
    return {
        "seq": 1,
        "tid": 1,
        "dev": dev,
        "request": hex(req),
        "nr": "0x2b",
        "rc": 0,
        "errno": 0,
        "in": buf.hex(),
        "out": buf.hex(),
    }


class IoctlCaptureTests(unittest.TestCase):
    def test_event_payload_masks_only_opaque_data(self) -> None:
        masks = replay_diff.load_field_masks()
        for cls in (0x05, 0x79):
            stock = dict(kind="alloc", status=0, pout="00" * 24, **{"class": cls})
            ours = dict(stock, pout="00" * 16 + "ff" * 8)
            self.assertEqual(replay_diff.compare_step_payload(stock, ours, masks), (16, 16, [], []))
            ours["pout"] = "00" * 15 + "ff" * 9
            compared, matched, diffs, volatile = replay_diff.compare_step_payload(stock, ours, masks)
            self.assertEqual((compared, matched, volatile), (16, 15, []))
            self.assertEqual([diff["offset"] for diff in diffs], [15])

    def test_capture_implicit_event_params(self) -> None:
        from native_fixture import run_rust

        source = (ROOT / "tools/ioctl_capture/nv_ioctl_capture.rs").read_text()
        sizes = ROOT / "tools/ioctl_capture/rm_alloc_param_sizes.rs"
        request = f'#[path = "{sizes}"] mod rm_alloc_param_sizes;\n'
        request += source[source.index("struct Request {"):source.index("fn write_hex(")]
        run_rust("""
use std::ffi::c_ulong;
const TOP_LIMIT: usize = 1024;
""" + request + """
fn main() {
    for size in [32,48] {
        let req = Request::new((size << 16) | (0x46 << 8) | 0x2b);
        let mut args = vec![0u8; req.capture_size()];
        let offset = if size == 32 { 24 } else { 32 };
        for (cls,bytes) in [(0x05u32,24), (0x79,24), (0x80,56), (0xffffffff,0)] {
            args.fill(0);
            args[12..16].copy_from_slice(&cls.to_le_bytes());
            assert_eq!(req.nested(&args,None), None);
            args[16..24].copy_from_slice(&42u64.to_le_bytes());
            assert_eq!(req.nested(&args[..offset+3],None), None);
            assert_eq!(req.nested(&args,None), (bytes != 0).then_some((42,bytes)));
            args[offset..offset+4].copy_from_slice(&4u32.to_le_bytes());
            assert_eq!(req.nested(&args,None), Some((42,4)));
        }
    }
}
""")

    def test_nested_parameter_snapshot_requires_full_reads(self):
        from native_fixture import run_rust

        source = (ROOT / "tools/ioctl_capture/nv_ioctl_capture.rs").read_text()
        sizes = ROOT / "tools/ioctl_capture/rm_alloc_param_sizes.rs"
        request = f'#[path = "{sizes}"] mod rm_alloc_param_sizes;\n'
        request += source[source.index("struct Request {"):source.index("fn write_hex(")]
        helpers = source[source.index("struct Parameters {"):source.index("#[derive(Clone, Copy)]\nstruct UvmLayout")]
        helpers = helpers[:helpers.index("impl Parameters")]
        complete = source[source.index("fn complete_list("):].split("\n}", 1)[0] + "\n}"
        run_rust("""
use std::ffi::c_ulong;
const TOP_LIMIT: usize = 1024;
""" + request + helpers + complete + """
fn main() {
    let request = Request::new((32 << 16) | (0x46 << 8) | 0x2a);
    let mut top = [0u8;32];
    let mut param = [0u8;24];
    param[8..16].copy_from_slice(&42u64.to_le_bytes());
    for abi in [None, Some("580"), Some("620")] {
        for (cmd, limit580, limit620, stride) in [
            (0x801104u32, 0x3au32, 0x3fu32, 8u64),
            (0x20800101, 0x46, 0x49, 8),
            (0x801102, 64, 64, 1), (0x801301, 64, 64, 1),
            (0x801401, 64, 64, 1), (0x801701, 64, 64, 1)
        ] {
            top[8..12].copy_from_slice(&cmd.to_le_bytes());
            let limit = if abi == Some("620") { limit620 } else { limit580 };
            for count in [0, 1, limit, limit+1, u32::MAX] {
                param[..4].copy_from_slice(&count.to_le_bytes());
                let expected = (1..=limit).contains(&count).then_some((42,u64::from(count)*stride));
                assert_eq!(request.control_list(&top,16,&param[..16],abi), expected);
                assert_eq!(request.control_list(&top,16,&param[..15],abi), None);
                assert_eq!(request.control_list(&top,24,&param,abi), None);
                assert_eq!(request.control_list(&top[..11],16,&param[..16],abi), None);
            }
        }
    }
    param[..4].copy_from_slice(&1u32.to_le_bytes());
    top[8..12].copy_from_slice(&0x801103u32.to_le_bytes());
    assert_eq!(request.control_list(&top,16,&param[..16],None),None);
    top[8..12].copy_from_slice(&0x801104u32.to_le_bytes());
    param[8..16].fill(0);
    assert_eq!(request.control_list(&top,16,&param[..16],None),None);
    for (before,after) in [(0,0),(0,16),(16,0),(8,16),(16,8),(16,16)] {
        let p = Parameters { address:42, requested:16,
            before:vec![0x11;before], after:vec![0x22;after] };
        assert_eq!(complete_list(&p),before == 16 && after == 16);
    }
}
""")

    def test_multi_gpu_node_kind_and_step_decoding(self) -> None:
        self.assertEqual(replay_diff.node_kind("/dev/nvidiactl"), "ctl")
        self.assertEqual(replay_diff.node_kind("/dev/nvidia0"), "gpu")
        self.assertEqual(replay_diff.node_kind("/dev/nvidia7"), "gpu")
        self.assertEqual(replay_diff.node_kind("/dev/nvidia-rs-rmapi-gpu3"), "gpu")
        self.assertEqual(replay_diff.node_kind("/dev/nvidia-uvm"), "uvm")
        self.assertEqual(replay_diff.node_kind("/dev/nvidia-rs-uvm"), "uvm")

        ctrl = replay_diff.step_of(_make_rm_control_record("/dev/nvidia3", 0x20800101, 16, 0))
        self.assertEqual(ctrl, {"kind": "control", "cmd": 0x20800101, "size": 16, "status": 0})

        alloc = replay_diff.step_of(_make_rm_alloc_48_record("/dev/nvidia-rs-rmapi-gpu5", 0x40, 128, 0))
        self.assertEqual(alloc, {"kind": "alloc", "class": 0x40, "size": 128, "status": 0})

    def test_cli_golden_diff_and_error_guards(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            raw = root / "sample.jsonl"
            recs = [
                _make_rm_control_record("/dev/nvidia1", 0x20800101, 16, 0),
                _make_rm_alloc_48_record("/dev/nvidia1", 0x40, 128, 0),
            ]
            raw.write_text("\n".join(json.dumps(r) for r in recs) + "\n")
            golden = root / "golden.json"
            baseline = root / "baseline.json"

            with redirect_stdout(io.StringIO()):
                rc = replay_diff.main(["golden", str(raw), "-o", str(golden)])
            self.assertEqual(rc, 0)

            with redirect_stdout(io.StringIO()):
                rc = replay_diff.main(["diff", str(golden), "sample", str(raw)])
            self.assertEqual(rc, 0)

            # --update-baseline without --baseline fails cleanly with exit 2.
            err = io.StringIO()
            with redirect_stderr(err):
                rc = replay_diff.main(["diff", str(golden), "sample", str(raw), "--update-baseline"])
            self.assertEqual(rc, 2)
            self.assertIn("--baseline", err.getvalue())

            # Unknown workload fails cleanly with exit 1 instead of KeyError.
            err = io.StringIO()
            with redirect_stderr(err):
                rc = replay_diff.main(["diff", str(golden), "missing", str(raw)])
            self.assertEqual(rc, 1)
            self.assertIn("not found", err.getvalue())

            # Baseline write/read round-trip.
            with redirect_stdout(io.StringIO()):
                rc = replay_diff.main(
                    ["diff", str(golden), "sample", str(raw), "--baseline", str(baseline), "--update-baseline"]
                )
            self.assertEqual(rc, 0)
            self.assertEqual(json.loads(baseline.read_text()), [])

    def test_baseline_counts_new_and_fixed_occurrences(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            raw = root / "candidate.jsonl"
            golden = root / "golden.json"
            baseline = root / "baseline.json"
            good = _make_rm_control_record("/dev/nvidiactl", 0x20800101, 16, 0)
            bad = _make_rm_control_record("/dev/nvidiactl", 0x20800101, 16, 0x56)
            steps = [replay_diff.step_of(good)] * 3
            golden.write_text(json.dumps({"workloads": {"sample": steps}}))
            args = ["diff", str(golden), "sample", str(raw), "--baseline", str(baseline)]

            raw.write_text("\n".join(map(json.dumps, [bad, bad, good])))
            with redirect_stdout(io.StringIO()):
                self.assertEqual(replay_diff.main([*args, "--update-baseline"]), 0)
            accepted = json.loads(baseline.read_text())
            self.assertEqual(len(accepted), 2)
            self.assertEqual(accepted[0], accepted[1])

            for count, report, code in [(3, "new 1, fixed 0", 1), (1, "new 0, fixed 1", 0)]:
                with self.subTest(count=count):
                    raw.write_text("\n".join(map(json.dumps, [bad] * count + [good] * (3 - count))))
                    output = io.StringIO()
                    with redirect_stdout(output):
                        self.assertEqual(replay_diff.main(args), code)
                    self.assertIn(report, output.getvalue())
                    self.assertEqual(json.loads(baseline.read_text()), accepted)

    def test_capture_uvm_status_uses_selected_abi(self) -> None:
        from native_fixture import run_rust
        source = (ROOT / "tools/ioctl_capture/nv_ioctl_capture.rs").read_text()
        layout = source[source.index("struct UvmLayout"):source.index("struct Request")]
        run_rust("""
use std::ffi::{c_int,c_ulong};
fn snapshot(address:usize, bytes:&mut [u8])->usize {
    assert_eq!(address, 100+9260);
    bytes.copy_from_slice(&6u32.to_ne_bytes());
    4
}
#[derive(Clone, Copy)]
""" + layout + """
fn main() {
    for dev in [b"/dev/nvidia-uvm".as_slice(),b"/dev/nvidia-rs-uvm"] {
        let get = |abi,req| UvmLayout::for_request(dev,Some(abi),req);
        for abi in ["580","620"] {
            for code in [0x1c,0x22,0xffff] {assert!(get(abi,code).is_none());}
            for code in [0x17,0x18] {
                if abi=="620" {assert!(get(abi,code).is_none()); continue;}
                let mut out=[0u8;16];
                out[8]=7;
                assert_eq!(get(abi,code).unwrap().read_status(0,&out,0),Some(7));
            }
            let map=get(abi,0x21).unwrap();
            assert_eq!(map.cap(),512);
            assert_eq!(map.read_status(0,&[0;512],100),Some(6));
            assert_eq!(map.read_status(0,&[0;511],100),None);
            assert_eq!(map.read_status(0,&[0;512],usize::MAX),None);
            for code in [0x25,0x44] {
                let req=get(abi,code).unwrap();
                assert_eq!(req.read_status(-1,&vec![0;req.cap()],100),None);
            }
            assert_eq!(get(abi,0x26).unwrap().cap(),20);
        }
        assert!(get("unknown",0x21).is_none());
    }
    assert!(UvmLayout::for_request(b"/dev/nvidia0",Some("580"),0x21).is_none());
}
""")

    def test_cli_rates_require_comparable_steps_and_bytes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            gold, raw, report = (Path(td) / name for name in ("gold.json", "ours.jsonl", "report.json"))
            stock = _make_rm_control_record("/dev/nvidiactl", 0x20800102, 2, 0)
            step = replay_diff.step_of(dict(stock, pout="0102"), keep_payload=True)
            gold.write_text(json.dumps({"workloads": {"sample": [step]}}))
            cli = [sys.executable, str(ROOT / "tools/ioctl_capture/replay_diff.py")]
            for candidate, expected, summary in (
                (_make_rm_alloc_48_record("/dev/nvidia1", 0x40, 16, 0), None, "status n/a"),
                (stock, 100.0, "status 100.0%, payload 0/1 (n/a bytes)"),
                (_make_rm_control_record("/dev/nvidiactl", 0x20800102, 2, 1), 0.0, "status 0.0%"),
            ):
                with self.subTest(summary=summary):
                    raw.write_text(json.dumps(candidate) + "\n")
                    diff = subprocess.run(
                        [*cli, "diff", str(gold), "sample", str(raw), "--diff-payload",
                         "--json-report", str(report)], capture_output=True, text=True, timeout=120, check=False)
                    self.assertEqual(diff.returncode, 1, diff.stderr)
                    self.assertIn(summary, diff.stdout)
                    metrics = json.loads(report.read_text())["metrics"]
                    self.assertEqual(metrics["status_match_rate_pct"], expected)
                    self.assertIsNone(metrics["payload_byte_match_rate_pct"])
                    score = subprocess.run(
                        [*cli, "score", str(gold), f"sample:{raw}"], capture_output=True, text=True, timeout=120, check=False)
                    self.assertEqual(score.returncode, 0, score.stderr)
                    self.assertEqual(json.loads(score.stdout)["workloads"][0]["metrics"], metrics)

    def test_alignment_distinguishes_rm_parameter_sizes(self) -> None:
        for kind, field, identifier in (("control", "cmd", 0x20800101),
                                        ("alloc", "class", 0x40)):
            with self.subTest(kind=kind):
                first = {"kind": kind, field: identifier, "size": 16, "status": 0}
                last = dict(first, size=32, status=0x57)
                extra = dict(first, size=48)
                issues, metrics = replay_diff.analyze_workload(
                    "sample", [first, last], [first, extra, last])
                self.assertEqual(metrics["matched_steps"], 2)
                self.assertEqual(metrics["status_matches"], 2)
                self.assertEqual(issues, [
                    f"sample: extra in ours: {kind} {field}={identifier:#x} status=0 size=48",
                ])

                issues, metrics = replay_diff.analyze_workload(
                    "sample", [first], [dict(first, size=32)])
                self.assertEqual(metrics["matched_steps"], 0)
                self.assertEqual(issues, [
                    f"sample: missing in ours: {kind} {field}={identifier:#x} status=0 size=16",
                    f"sample: extra in ours: {kind} {field}={identifier:#x} status=0 size=32",
                ])

                # A single-size divergence also carries its stable size.
                issues, _ = replay_diff.analyze_workload(
                    "sample", [first], [first, first])
                self.assertEqual(issues, [
                    f"sample: extra in ours: {kind} {field}={identifier:#x} status=0 size=16",
                ])

    def test_baseline_keeps_size_identity_after_other_size_disappears(self) -> None:
        for kind, make, identifier in (
            ("control", _make_rm_control_record, 0x20800101),
            ("alloc", _make_rm_alloc_48_record, 0x40),
        ):
            for direction in ("extra", "missing"):
                with self.subTest(kind=kind, direction=direction), tempfile.TemporaryDirectory() as td:
                    root = Path(td)
                    golden, candidate, baseline, report = (
                        root / name for name in ("gold.json", "cand.jsonl", "base.json", "report.json")
                    )
                    records = [make("/dev/nvidia1", identifier, size, 0) for size in (16, 32, 48)]
                    def compare(gold, cand, update=False):
                        golden.write_text(json.dumps({"workloads": {"sample": [
                            replay_diff.step_of(r) for r in gold
                        ]}}))
                        candidate.write_text("".join(json.dumps(r) + "\n" for r in cand))
                        args = ["diff", str(golden), "sample", str(candidate),
                                "--baseline", str(baseline), "--json-report", str(report)]
                        with redirect_stdout(io.StringIO()):
                            rc = replay_diff.main(args + (["--update-baseline"] if update else []))
                        return rc, json.loads(report.read_text())

                    gold, cand = ([], records[:2]) if direction == "extra" else (records[:2], [])
                    self.assertEqual(compare(gold, cand, update=True)[0], 0)
                    accepted = json.loads(baseline.read_text())
                    self.assertEqual(len(accepted), 2)
                    # Keep the same golden transcript for both comparisons.
                    reduced = (gold, records[:1]) if direction == "extra" else (gold, records[1:2])
                    rc, result = compare(*reduced)
                    self.assertEqual(rc, 0)
                    self.assertEqual(result["new"], [])
                    self.assertEqual(len(result["fixed"]), 1)
                    self.assertTrue(result["fixed"][0].endswith("size=32"))
                    self.assertEqual(len(result["divergences"]), 1)
                    self.assertTrue(result["divergences"][0].endswith("size=16"))
                    # A different size is never accepted by a prior entry.
                    if direction == "extra":
                        rc, result = compare(gold, records[2:])
                    else:
                        rc, result = compare([*gold, records[2]], records[:2])
                    self.assertEqual(rc, 1)
                    self.assertEqual(len(result["new"]), 1)
                    self.assertTrue(result["new"][0].endswith("size=48"))
                    # A size-free legacy entry cannot identify the accepted size.
                    baseline.write_text(json.dumps([s.rsplit(" size=", 1)[0] for s in accepted]))
                    self.assertEqual(compare(*reduced)[0], 1)

    def test_inforom_object_input_selector(self) -> None:
        for pin, expected in (
            ("4543430000", "454343"),
            ("454343ffff", "454343"),
            ("454343", None),
            ("bad hex", None),
            (None, None),
        ):
            with self.subTest(pin=pin):
                record = _make_rm_control_record("/dev/nvidiactl", 0x2080014b, 5, 0)
                record["pin"] = pin
                self.assertEqual(replay_diff.step_of(record).get("inforom_object"), expected)

    def test_inforom_alignment_distinguishes_objects_and_preserves_legacy_labels(self) -> None:
        def query(tag, status):
            record = _make_rm_control_record("/dev/nvidiactl", 0x2080014b, 5, status)
            record["pin"] = (tag + bytes(2)).hex()
            return replay_diff.step_of(record)

        obd, pwr, ecc = query(b"OBD", 0), query(b"PWR", 0x57), query(b"ECC", 0)
        gold = [obd, pwr]
        issues, metrics = replay_diff.analyze_workload("smi", gold, [obd, ecc, pwr])
        self.assertEqual(issues, [
            "smi: extra in ours: control cmd=0x2080014b inforom_object=454343 status=0 size=5",
        ])
        self.assertEqual(metrics["status_matches"], 2)
        oversized = _make_rm_control_record("/dev/nvidiactl", replay_diff.INFOROM_OBJECT_VERSION, 6, 0x57)
        oversized["pin"] = "505752000000"
        step = replay_diff.step_of(oversized)
        self.assertNotIn("inforom_object", step)
        issues, _ = replay_diff.analyze_workload("smi", [pwr], [step])
        self.assertEqual(len(issues), 2)
        changed = dict(pwr, status=0)
        issues, _ = replay_diff.analyze_workload("smi", gold, [obd, changed])
        self.assertEqual(issues, [
            "smi: control cmd=0x2080014b inforom_object=505752: stock status=87 size=5 ours status=0 size=5",
        ])
        legacy = [{k: v for k, v in step.items() if k != "inforom_object"} for step in gold]
        for left, right in ((legacy, gold), (gold, legacy)):
            with self.subTest(left=left, right=right):
                self.assertEqual(replay_diff.analyze_workload("smi", left, right)[0], [])
        # A partial trace must retain the legacy label rather than split a query
        # whose selector was not recorded.
        issues, _ = replay_diff.analyze_workload("smi", gold, [legacy[0], changed])
        self.assertEqual(issues, [
            "smi: control cmd=0x2080014b: stock status=87 size=5 ours status=0 size=5",
        ])

    def test_shim_compiles_cleanly_and_preserves_errno_on_non_nvidia_fd(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            so_path = root / "nv_ioctl_capture.so"
            next_so = root / "next_ioctl.so"
            next_rs = root / "next_ioctl.rs"
            probe_rs = root / "probe.rs"
            probe_bin = root / "probe"
            rustc = [os.environ.get("RUSTC", "rustc"), "--edition=2024", "-O", "-D", "warnings"]

            subprocess.run(
                [*rustc, "--crate-type=cdylib", "-o", str(so_path),
                 str(ROOT / "tools" / "ioctl_capture" / "nv_ioctl_capture.rs")],
                check=True,
                timeout=120,
            )

            # The second interposer simulates libc. The successful request must
            # see the original errno after the capture shim's failed readlink.
            next_rs.write_text(
                """
use std::ffi::{c_int, c_ulong};

const EIO: c_int = 5;
const EACCES: c_int = 13;
const ENOTTY: c_int = 25;

unsafe extern "C" {
    fn __errno_location() -> *mut c_int;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn readlink(path: *const i8, buf: *mut u8, size: usize) -> isize {
    let name: &[u8] = match unsafe { std::ffi::CStr::from_ptr(path) }.to_bytes() {
        b"/proc/self/fd/123" | b"/proc/self/fd/125" => b"/dev/nvidiactl",
        b"/proc/self/fd/124" => b"/dev/nvidia-uvm",
        _ => return -1,
    };
    if size < name.len() { return -1; }
    unsafe { std::ptr::copy_nonoverlapping(name.as_ptr(), buf, name.len()) };
    name.len() as isize
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ioctl(fd: c_int, req: c_ulong, mut args: ...) -> c_int {
    if fd == 125 {
        let top = unsafe { args.next_arg::<*mut u64>() };
        let params = unsafe { *top.add(2) as *const u64 };
        let ptr = unsafe { *params.add(1) as *mut u8 };
        if !ptr.is_null() { unsafe { ptr.write(0x22) }; }
        return 0;
    }
    if fd == 124 { return 0; }
    let errno = unsafe { __errno_location() };
    if req == 0x1234 {
        let incoming = unsafe { errno.read() };
        if incoming != EACCES {
            eprintln!("incoming errno clobbered before real_ioctl: got {incoming}, expected {EACCES}");
            unsafe { errno.write(EIO) };
            return -1;
        }
        return 0;
    }
    unsafe { errno.write(ENOTTY) };
    -1
}
"""
            )
            subprocess.run(
                [*rustc, "--crate-type=cdylib", "-o", str(next_so), str(next_rs)], check=True
            , timeout=120)

            probe_rs.write_text(
                """
use std::ffi::{c_int, c_ulong, c_void};
use std::ptr;

const EACCES: c_int = 13;
const ENOTTY: c_int = 25;

unsafe extern "C" {
    fn __errno_location() -> *mut c_int;
    fn ioctl(fd: c_int, req: c_ulong, ...) -> c_int;
}

fn check(req: c_ulong, start_errno: c_int, expected: (c_int, c_int)) {
    // Keep errno as a raw pointer because the interposers may write to it.
    let errno = unsafe { __errno_location() };
    unsafe { errno.write(start_errno) };
    let rc = unsafe { ioctl(-1, req, ptr::null_mut::<c_void>()) };
    let actual = (rc, unsafe { errno.read() });
    assert_eq!(actual, expected, "ioctl {req:#x} returned the wrong result or errno");
}

fn main() {
    if std::env::args().len() > 1 {
        let mut params = [0u8; 128];
        params[127] = 0xab;
        let mut alloc = [0u32; 12];
        alloc[3] = 0x40;
        let address = params.as_ptr() as u64;
        alloc[4] = address as u32;
        alloc[5] = (address >> 32) as u32;
        let mut mapping = [0u32; 0x2430 / 4];
        mapping[0x242c / 4] = 0x56;
        unsafe {
            ioctl(123, 0xc030462b, alloc.as_mut_ptr());
            alloc[8] = 4;
            ioctl(123, 0xc030462b, alloc.as_mut_ptr());
            alloc[8] = 0;
            alloc[3] = 0x41;
            ioctl(123, 0xc030462b, alloc.as_mut_ptr());
            alloc[3] = u32::MAX;
            ioctl(123, 0xc030462b, alloc.as_mut_ptr());
            ioctl(124, 0x49, mapping.as_mut_ptr());
            ioctl(124, 0x21, mapping.as_mut_ptr());
            ioctl(124, 0x21, ptr::null_mut::<c_void>());
            let mut list = [0x11u8;16];
            let mut inner = [2u64,list.as_mut_ptr() as u64];
            let mut top = [0u64,0x801104,inner.as_mut_ptr() as u64,16];
            ioctl(125, 0xc020462a, top.as_mut_ptr());
            inner[1] = 0;
            top[2] = inner.as_mut_ptr() as u64;
            ioctl(125, 0xc020462a, top.as_mut_ptr());
        }
        return;
    }
    check(0x1234, EACCES, (0, EACCES));
    check(0x5678, 0, (-1, ENOTTY));
}
"""
            )
            subprocess.run([*rustc, "-o", str(probe_bin), str(probe_rs)], check=True, timeout=120)
            env = dict(
                os.environ,
                LD_PRELOAD=f"{so_path}:{next_so}",
                NV_CAPTURE_OUT=str(root / "out.jsonl"),
            )
            subprocess.run([str(probe_bin)], env=env, check=True, timeout=120)
            self.assertFalse((root / "out.jsonl").exists())
            subprocess.run([str(probe_bin), "alloc"], env=dict(env, NV_CAPTURE_UVM_ABI="580"), check=True, timeout=120)
            implicit, explicit, small, other, create, mapping, unreadable, full, null = map(
                json.loads, (root / "out.jsonl").read_text().splitlines())
            self.assertEqual(implicit["pin"], "00" * 127 + "ab")
            self.assertEqual(implicit["pout"], implicit["pin"])
            self.assertEqual(explicit["pin"], "00" * 4)
            self.assertEqual(small["pin"], "00" * 4)
            self.assertNotIn("pin", other)
            self.assertEqual(replay_diff.step_of(create)["rm_status"], 0)
            self.assertEqual(replay_diff.step_of(mapping)["rm_status"], 0x56)
            self.assertNotIn("rm_status", unreadable)
            self.assertEqual(full["pin2"], "11" * 16)
            self.assertEqual(full["pout2"], "22" + "11" * 15)
            self.assertNotIn("pin2", null)
            self.assertNotIn("pout2", null)

    def test_golden_rejects_duplicate_workload_names_before_writing(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            output = root / "golden.json"
            output.write_text("previous golden")
            args = ["golden"]
            for index in range(2):
                raw = root / str(index) / "sample.jsonl"
                raw.parent.mkdir()
                raw.write_text(json.dumps(_make_rm_control_record("/dev/nvidiactl", 0x20800101, 16, index)))
                args.append(str(raw))
            error = io.StringIO()
            with redirect_stderr(error):
                self.assertEqual(replay_diff.main([*args, "-o", str(output)]), 2)
            self.assertIn("duplicate workload 'sample'", error.getvalue())
            self.assertEqual(output.read_text(), "previous golden")

    def test_shim_captures_params_over_64k_and_flags_truncation(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            so_path = root / "nv_ioctl_capture.so"
            fake_so = root / "fake_ioctl.so"
            fake_c = root / "fake_ioctl.c"
            probe_c = root / "probe.c"
            probe_bin = root / "probe"
            out_path = root / "out.jsonl"

            subprocess.run(
                [os.environ.get("RUSTC", "rustc"), "--edition=2024", "-O", "-D", "warnings",
                 "--crate-type=cdylib", "-o", str(so_path),
                 str(ROOT / "tools" / "ioctl_capture" / "nv_ioctl_capture.rs")],
                check=True,
                timeout=120,
            )

            fake_c.write_text(
                """
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static void *(*real_malloc)(size_t);

void *malloc(size_t n) {
    if (!real_malloc) real_malloc = dlsym(RTLD_NEXT, "malloc");
    if (n == 70000U && getenv("NV_CAPTURE_TEST_FAIL_ALLOC")) {
        errno = ENOMEM;
        return NULL;
    }
    return real_malloc(n);
}

ssize_t readlink(const char *path, char *dst, size_t capacity) {
    const char *dev = NULL;
    if (strcmp(path, "/proc/self/fd/555") == 0)
        dev = "/dev/nvidia0";
    else if (strcmp(path, "/proc/self/fd/556") == 0)
        dev = "/dev/nvidia-modeset";
    else if (strcmp(path, "/proc/self/fd/557") == 0)
        dev = "/dev/dri/card0";
    if (!dev)
        return syscall(SYS_readlinkat, AT_FDCWD, path, dst, capacity);
    size_t n = strlen(dev);
    if (n > capacity) n = capacity;
    memcpy(dst, dev, n);
    return (ssize_t)n;
}

int ioctl(int fd, unsigned long req, ...) {
    if (fd != 555 && fd != 556 && fd != 557) {
        errno = EBADF;
        return -1;
    }
    unsigned type = (req >> 8) & 0xff;
    unsigned nr = req & 0xff;
    __builtin_va_list ap;
    __builtin_va_start(ap, req);
    unsigned char *arg = __builtin_va_arg(ap, unsigned char *);
    __builtin_va_end(ap);
    uint32_t cmd = 0;
    uint64_t pptr = 0;
    uint64_t plen64 = 0;
    if (type == 'F' && nr == 0x2a) {
        uint32_t plen = 0;
        memcpy(&cmd, arg + 8, 4);
        memcpy(&pptr, arg + 16, 8);
        memcpy(&plen, arg + 24, 4);
        plen64 = plen;
    } else if (type == 'F' && nr == 0x2b) {
        uint32_t plen = 0;
        memcpy(&pptr, arg + 16, 8);
        memcpy(&plen, arg + 32, 4);
        plen64 = plen;
    } else if (type == 'm' && nr == 0) {
        uint32_t plen = 0;
        memcpy(&plen, arg + 4, 4);
        memcpy(&pptr, arg + 8, 8);
        plen64 = plen;
    } else if (type == 'd' && nr == 0x41) {
        memcpy(&pptr, arg + 8, 8);
        memcpy(&plen64, arg + 16, 8);
    }
    unsigned char *buf = (unsigned char *)(uintptr_t)pptr;
    if (type == 'm' && nr == 0 && buf && plen64 == 67396ULL) {
        buf[0] = 0xf0;
        buf[65535] = 0xf1;
        buf[65536] = 0xf2;
        buf[plen64 - 1] = 0xf3;
    } else if (type == 'd' && nr == 0x41 && buf && plen64 == 67396ULL) {
        buf[0] = 0x90;
        buf[65535] = 0x91;
        buf[65536] = 0x92;
        buf[plen64 - 1] = 0x93;
    } else if (type == 'd' && nr == 0x41 && buf && plen64 == ((1ULL << 32) + 64ULL)) {
        buf[0] = 0xa0;
        buf[65536] = 0xa1;
        buf[(16U << 20) - 1] = 0xa2;
    } else if (buf && plen64 == 64ULL) {
        memset(buf, 0xb1, (size_t)plen64);
    } else if (buf && plen64 == 67396ULL) {
        buf[0] = 0xc0;
        buf[65535] = 0xc1;
        buf[65536] = 0xc2;
        buf[plen64 - 1] = 0xc3;
    } else if (buf && plen64 == ((16ULL << 20) + 64ULL)) {
        buf[0] = 0xd0;
        buf[65536] = 0xd1;
        buf[(16U << 20) - 1] = 0xd2;
        buf[16U << 20] = 0xd3;
    } else if (type == 'F' && nr == 0x2a && cmd == 0x2080beefU && buf) {
        long ps = sysconf(_SC_PAGESIZE);
        size_t page = ps > 0 ? (size_t)ps : 4096U;
        if (plen64 == (uint64_t)(2 * page)) {
            buf[0] = 0xe1;
            buf[page - 1] = 0xe2;
        }
    }
    return 0;
}
"""
            )
            subprocess.run(
                ["gcc", "-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-Werror",
                 "-o", str(fake_so), str(fake_c), "-ldl"],
                check=True,
                timeout=120,
            )

            probe_c.write_text(
                """
#define _GNU_SOURCE
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

struct rm_ctrl {
    uint32_t hClient, hObject, cmd, flags;
    uint64_t params;
    uint32_t paramsSize, status;
};

struct rm_alloc48 {
    uint32_t hRoot, hParent, hNew, hClass;
    uint64_t pAllocParms, pRights;
    uint32_t paramsSize, flags, status, pad;
};

struct nvkms_req {
    uint32_t cmd, size;
    uint64_t address;
};

struct drm_req {
    uint64_t handle, address, size;
};

static int send_ctrl(uint32_t cmd, void *buf, uint32_t len) {
    struct rm_ctrl p = {1, 2, cmd, 0, (uint64_t)(uintptr_t)buf, len, 0};
    unsigned long req = (3UL << 30) | ((unsigned long)sizeof(p) << 16) | ('F' << 8) | 0x2aUL;
    return ioctl(555, req, &p);
}

static int send_alloc48(uint32_t cls, void *buf, uint32_t len) {
    struct rm_alloc48 p = {1, 2, 3, cls, (uint64_t)(uintptr_t)buf, 0, len, 0, 0, 0};
    unsigned long req = (3UL << 30) | ((unsigned long)sizeof(p) << 16) | ('F' << 8) | 0x2bUL;
    return ioctl(555, req, &p);
}

static int send_nvkms(void *buf, uint32_t len) {
    struct nvkms_req p = {1, len, (uint64_t)(uintptr_t)buf};
    unsigned long req = (3UL << 30) | ((unsigned long)sizeof(p) << 16) | ('m' << 8) | 0x00UL;
    return ioctl(556, req, &p);
}

static int send_drm(void *buf, uint64_t len64) {
    struct drm_req p = {1, (uint64_t)(uintptr_t)buf, len64};
    unsigned long req = (3UL << 30) | ((unsigned long)sizeof(p) << 16) | ('d' << 8) | 0x41UL;
    return ioctl(557, req, &p);
}

int main(void) {
    /* 1. Small 64 B control */
    unsigned char small[64];
    memset(small, 0x11, sizeof(small));
    if (send_ctrl(0x20800101U, small, sizeof(small)) != 0) return 1;

    /* 2. 67,396 B control (matches 0x2080a0a4 size on GM107/GP106) */
    uint32_t n67 = 67396U;
    unsigned char *b67 = calloc(1, n67);
    if (!b67) return 2;
    b67[0] = 0x20;
    b67[65535] = 0x21;
    b67[65536] = 0x22;
    b67[n67 - 1] = 0x23;
    if (send_ctrl(0x2080a0a4U, b67, n67) != 0) return 3;

    /* 3. 67,396 B RM_ALLOC (NVOS64 48-byte struct) */
    memset(b67, 0x33, n67);
    if (send_alloc48(0x40U, b67, n67) != 0) return 4;

    /* 4. Over MAX_PARAM_BYTES (16 MiB + 64 B) */
    uint32_t nbig = (16U << 20) + 64U;
    unsigned char *big = malloc(nbig);
    if (!big) return 5;
    memset(big, 0x5a, nbig);
    if (send_ctrl(0x2080cafeU, big, nbig) != 0) return 6;

    /* 5. Short read (one mapped page followed by a PROT_NONE guard page) */
    long ps = sysconf(_SC_PAGESIZE);
    if (ps <= 0) return 7;
    size_t page = (size_t)ps;
    unsigned char *guard = mmap(NULL, 2 * page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (guard == MAP_FAILED) return 7;
    if (mprotect(guard + page, page, PROT_NONE) != 0) return 8;
    memset(guard, 0x77, page);
    if (send_ctrl(0x2080beefU, guard, (uint32_t)(2 * page)) != 0) return 9;
    munmap(guard, 2 * page);

    /* 6. Allocation failure sentinel (70,000 B) */
    /* Keep the caller's buffer out of the malloc fault injection, including on musl. */
    static unsigned char oom_buf[70000];
    errno = EAGAIN;
    if (send_ctrl(0x2080deadU, oom_buf, 70000U) != 0 || errno != EAGAIN) return 11;

    /* 7. 67,396 B NVKMS ioctl */
    memset(b67, 0x44, n67);
    b67[0] = 0x40;
    b67[65535] = 0x41;
    b67[65536] = 0x42;
    b67[n67 - 1] = 0x43;
    if (send_nvkms(b67, n67) != 0) return 12;

    /* 8. 67,396 B DRM ioctl */
    memset(b67, 0x66, n67);
    b67[0] = 0x60;
    b67[65535] = 0x61;
    b67[65536] = 0x62;
    b67[n67 - 1] = 0x63;
    if (send_drm(b67, n67) != 0) return 13;
    free(b67);

    /* 9. 64-bit DRM length (2^32 + 64 B) must not narrow to uint32_t (64 B) */
    memset(big, 0x88, nbig);
    if (send_drm(big, (1ULL << 32) + 64ULL) != 0) return 14;
    free(big);
    return 0;
}
"""
            )
            subprocess.run(["gcc", "-O2", "-o", str(probe_bin), str(probe_c)], check=True, timeout=120)
            env = dict(
                os.environ,
                LD_PRELOAD=f"{so_path}:{fake_so}",
                NV_CAPTURE_OUT=str(out_path),
                NV_CAPTURE_DRM="1",
                NV_CAPTURE_TEST_FAIL_ALLOC="1",
            )
            start_ns = time.monotonic_ns()
            subprocess.run([str(probe_bin)], env=env, check=True, timeout=120)
            end_ns = time.monotonic_ns()

            recs = [json.loads(line) for line in out_path.read_text(encoding="utf-8").splitlines()]
            self.assertEqual(len(recs), 9)
            # Every record has its start time, in call order on this single thread.
            starts = [r["t_ns"] for r in recs]
            self.assertGreaterEqual(starts[0], start_ns)
            for record, limit in zip(recs, starts[1:] + [end_ns]):
                self.assertGreaterEqual(record["dur_ns"], 0)
                self.assertLessEqual(record["t_ns"] + record["dur_ns"], limit)

            # 1. Small 64 B control: whole, no truncation fields.
            r0 = recs[0]
            self.assertNotIn("param_truncated", r0)
            self.assertEqual(bytes.fromhex(r0["pin"]), bytes([0x11]) * 64)
            self.assertEqual(bytes.fromhex(r0["pout"]), bytes([0xb1]) * 64)
            self.assertEqual(replay_diff.step_of(r0)["size"], 64)

            # 2. 67,396 B control: kept whole past 64 KiB.
            r1 = recs[1]
            self.assertNotIn("param_truncated", r1)
            pin1, pout1 = bytes.fromhex(r1["pin"]), bytes.fromhex(r1["pout"])
            self.assertEqual(len(pin1), 67396)
            self.assertEqual(len(pout1), 67396)
            self.assertEqual((pin1[0], pin1[65535], pin1[65536], pin1[-1]), (0x20, 0x21, 0x22, 0x23))
            self.assertEqual((pout1[0], pout1[65535], pout1[65536], pout1[-1]), (0xc0, 0xc1, 0xc2, 0xc3))
            step1 = replay_diff.step_of(r1); step1.pop("dur_ns", None)
            self.assertEqual(step1, {"kind": "control", "cmd": 0x2080a0a4, "size": 67396, "status": 0})

            # 3. 67,396 B RM_ALLOC: kept whole past 64 KiB.
            r2 = recs[2]
            self.assertNotIn("param_truncated", r2)
            pin2, pout2 = bytes.fromhex(r2["pin"]), bytes.fromhex(r2["pout"])
            self.assertEqual(len(pin2), 67396)
            self.assertEqual(len(pout2), 67396)
            self.assertEqual((pout2[0], pout2[65535], pout2[65536], pout2[-1]), (0xc0, 0xc1, 0xc2, 0xc3))
            step2 = replay_diff.step_of(r2); step2.pop("dur_ns", None)
            self.assertEqual(step2, {"kind": "alloc", "class": 0x40, "size": 67396, "status": 0})

            # 4. Over 16 MiB bound: capped at 16 MiB and explicitly marked truncated.
            cap = 16 << 20
            r3 = recs[3]
            self.assertTrue(r3["param_truncated"])
            self.assertEqual(r3["param_size"], cap + 64)
            self.assertEqual(r3["param_kept_in"], cap)
            self.assertEqual(r3["param_kept_out"], cap)
            self.assertEqual(len(r3["pin"]), cap * 2)
            self.assertEqual(len(r3["pout"]), cap * 2)
            self.assertEqual(r3["pin"][:2], "5a")
            self.assertEqual(r3["pout"][:2], "d0")
            self.assertEqual(r3["pout"][65536 * 2 : 65536 * 2 + 2], "d1")
            self.assertEqual(r3["pout"][(cap - 1) * 2 : cap * 2], "d2")

            # 5. Short read at PROT_NONE boundary: marked truncated with exact kept counts.
            page = os.sysconf("SC_PAGE_SIZE")
            r4 = recs[4]
            self.assertTrue(r4["param_truncated"])
            self.assertEqual(r4["param_size"], 2 * page)
            self.assertEqual(r4["param_kept_in"], page)
            self.assertEqual(r4["param_kept_out"], page)
            pin4, pout4 = bytes.fromhex(r4["pin"]), bytes.fromhex(r4["pout"])
            self.assertEqual(len(pin4), page)
            self.assertEqual(len(pout4), page)
            self.assertEqual((pout4[0], pout4[page - 1]), (0xe1, 0xe2))

            # 6. Allocation failure: marked truncated with 0 bytes kept and errno preserved.
            r5 = recs[5]
            self.assertTrue(r5["param_truncated"])
            self.assertEqual(r5["param_size"], 70000)
            self.assertEqual(r5["param_kept_in"], 0)
            self.assertEqual(r5["param_kept_out"], 0)
            self.assertEqual(r5["pin"], "")
            self.assertEqual(r5["pout"], "")

            # 7. NVKMS 67,396 B ioctl: kept whole past 64 KiB.
            r6 = recs[6]
            self.assertEqual(r6["dev"], "/dev/nvidia-modeset")
            self.assertNotIn("param_truncated", r6)
            pin6, pout6 = bytes.fromhex(r6["pin"]), bytes.fromhex(r6["pout"])
            self.assertEqual(len(pin6), 67396)
            self.assertEqual(len(pout6), 67396)
            self.assertEqual((pin6[0], pin6[65535], pin6[65536], pin6[-1]), (0x40, 0x41, 0x42, 0x43))
            self.assertEqual((pout6[0], pout6[65535], pout6[65536], pout6[-1]), (0xf0, 0xf1, 0xf2, 0xf3))

            # 8. DRM 67,396 B ioctl: kept whole past 64 KiB.
            r7 = recs[7]
            self.assertEqual(r7["dev"], "/dev/dri/card0")
            self.assertNotIn("param_truncated", r7)
            pin7, pout7 = bytes.fromhex(r7["pin"]), bytes.fromhex(r7["pout"])
            self.assertEqual(len(pin7), 67396)
            self.assertEqual(len(pout7), 67396)
            self.assertEqual((pin7[0], pin7[65535], pin7[65536], pin7[-1]), (0x60, 0x61, 0x62, 0x63))
            self.assertEqual((pout7[0], pout7[65535], pout7[65536], pout7[-1]), (0x90, 0x91, 0x92, 0x93))

            # 9. DRM 64-bit length (2^32 + 64 B): full length retained, flagged truncated at 16 MiB.
            drm_big_len = (1 << 32) + 64
            r8 = recs[8]
            self.assertEqual(r8["dev"], "/dev/dri/card0")
            self.assertTrue(r8["param_truncated"])
            self.assertEqual(r8["param_size"], drm_big_len)
            self.assertEqual(r8["param_kept_in"], cap)
            self.assertEqual(r8["param_kept_out"], cap)
            self.assertEqual(len(r8["pin"]), cap * 2)
            self.assertEqual(len(r8["pout"]), cap * 2)
            self.assertEqual(r8["pin"][:2], "88")
            self.assertEqual(r8["pout"][:2], "a0")
            self.assertEqual(r8["pout"][65536 * 2 : 65536 * 2 + 2], "a1")
            self.assertEqual(r8["pout"][(cap - 1) * 2 : cap * 2], "a2")

            # 10. Documented replay coverage verifier accepts whole 67,396 B and implicit 24 B event allocs, and rejects truncated records.
            doc = (ROOT / "docs" / "REPLAY_TESTING.md").read_text(encoding="utf-8")
            m = re.search(
                r"""python3 - "\$capture" "\$alloc_class_policy" <<'PY'[^\n]*\n(.*?)\nPY""",
                doc,
                re.S,
            )
            self.assertIsNotNone(m, "coverage verifier snippet missing from docs/REPLAY_TESTING.md")
            snippet = m.group(1)
            sizes_path = root / "alloc-class-sizes.json"
            sizes_path.write_text('{"0x5": 24}\n', encoding="utf-8")
            cov_env = dict(os.environ, NV_CAPTURE_ALLOC_CLASS_SIZES=str(sizes_path))
            policy = str(ROOT / "src" / "nvidia" / "src" / "resources.rs")

            def run_cov(record: dict) -> subprocess.CompletedProcess[str]:
                cap_path = root / "cov.jsonl"
                cap_path.write_text(json.dumps(record) + "\n", encoding="utf-8")
                return subprocess.run(
                    [sys.executable, "-", str(cap_path), policy],
                    input=snippet,
                    text=True,
                    capture_output=True,
                    env=cov_env,
                    timeout=120, check=False,
                )

            ok = run_cov(r1)
            self.assertEqual(ok.returncode, 0, ok.stderr)

            ev_buf = struct.pack("<IIIIQQIIII", 1, 2, 3, 0x05, 0x1000, 0, 0, 0, 0, 0)
            ev_req = (3 << 30) | (len(ev_buf) << 16) | (0x46 << 8) | 0x2B
            ev_rec = {
                "seq": 9, "tid": 1, "dev": "/dev/nvidia0", "request": hex(ev_req),
                "nr": "0x2b", "rc": 0, "errno": 0, "in": ev_buf.hex(), "out": ev_buf.hex(),
                "pout": "00" * 24,
            }
            ok_ev = run_cov(ev_rec)
            self.assertEqual(ok_ev.returncode, 0, ok_ev.stderr)

            flagged_full = dict(r1, param_truncated=True, param_size=67396, param_kept_in=67396, param_kept_out=67396)
            unflagged_short = dict(r1, pout=r1["pout"][:-2])
            flagged_build_ver = dict(_make_rm_control_record("/dev/nvidia0", 0x101, 40, 0), pout="aa" * 40, param_truncated=True, param_size=40, param_kept_in=40, param_kept_out=40)
            for label, bad_rec, needle in (
                ("over-16mib", r3, "param_truncated"),
                ("short-read", r4, "param_truncated"),
                ("alloc-failed", r5, "param_truncated"),
                ("flagged-full", flagged_full, "param_truncated"),
                ("unflagged-short", unflagged_short, "captured 67395 payload bytes, expected 67396"),
                ("flagged-build-ver", flagged_build_ver, "param_truncated=True"),
            ):
                with self.subTest(coverage=label):
                    res = run_cov(bad_rec)
                    self.assertEqual(res.returncode, 1, f"{label}: expected rc=1, stderr={res.stderr}")
                    self.assertIn(needle, res.stderr)

            # 8. replay_diff keeps whole records unchanged and marks truncated records incomplete.
            s1 = replay_diff.step_of(r1, keep_payload=True)
            self.assertNotIn("param_truncated", s1)
            issues_ok, metrics_ok = replay_diff.analyze_workload("whole", [s1], [s1], diff_payload=True)
            self.assertEqual(issues_ok, [])
            self.assertEqual(metrics_ok["payload_exact_matches"], 1)
            self.assertEqual(metrics_ok["payload_byte_match_rate_pct"], 100.0)

            s4 = replay_diff.step_of(r4, keep_payload=True)
            s5 = replay_diff.step_of(r5, keep_payload=True)
            self.assertTrue(s4["param_truncated"])
            self.assertTrue(s5["param_truncated"])
            s_oom_whole = replay_diff.step_of(
                _make_rm_control_record("/dev/nvidia0", 0x2080dead, 70000, 0) | {"pout": "aa" * 70000},
                keep_payload=True,
            )
            self.assertNotIn("param_truncated", s_oom_whole)

            # Direct compare_step_payload refuses truncated records as incomplete.
            cmp_b, mat_b, s_diffs, v_diffs = replay_diff.compare_step_payload(s4, s4, {"controls": {}, "allocs": {}})
            self.assertEqual((cmp_b, mat_b, v_diffs), (0, 0, []))
            self.assertTrue(s_diffs and s_diffs[0]["incomplete"])

            # analyze_workload never skips or matches truncated records.
            for label, gs, cs, expected_issue in (
                ("short-both", s4, s4, "incomplete payload (stock and candidate truncated)"),
                ("oom-gold", s5, s_oom_whole, "incomplete payload (stock truncated)"),
                ("oom-cand", s_oom_whole, s5, "incomplete payload (candidate truncated)"),
                ("oom-both", s5, s5, "incomplete payload (stock and candidate truncated)"),
            ):
                with self.subTest(diff=label):
                    issues, metrics = replay_diff.analyze_workload("trunc", [gs], [cs], diff_payload=True)
                    self.assertEqual(issues, [f"trunc: control cmd={gs['cmd']:#x}: {expected_issue}"])
                    self.assertEqual(metrics["payload_checked_steps"], 1)
                    self.assertEqual(metrics["payload_exact_matches"], 0)
                    self.assertIsNone(metrics["payload_byte_match_rate_pct"])
                    self.assertTrue(metrics["payload_mismatches"][0]["first_diff"]["incomplete"])

            # CLI diff & score on short-read truncated capture agree with #2100's n/a / null rates.
            cli = [sys.executable, str(ROOT / "tools" / "ioctl_capture" / "replay_diff.py")]
            short_jsonl = root / "short.jsonl"
            short_jsonl.write_text(json.dumps(r4) + "\n", encoding="utf-8")
            report_path = root / "trunc-report.json"
            diff_res = subprocess.run(
                [*cli, "diff", str(short_jsonl), "trunc", str(short_jsonl),
                 "--gold-raw", "--diff-payload", "--json-report", str(report_path)],
                capture_output=True, text=True,
                timeout=120, check=False,
            )
            self.assertEqual(diff_res.returncode, 1, diff_res.stderr)
            self.assertIn("payload 0/1 (n/a bytes)", diff_res.stdout)
            report_metrics = json.loads(report_path.read_text(encoding="utf-8"))["metrics"]
            self.assertIsNone(report_metrics["payload_byte_match_rate_pct"])

            gold_json = root / "trunc-gold.json"
            gold_json.write_text(json.dumps({"workloads": {"trunc": [s5]}}), encoding="utf-8")
            oom_jsonl = root / "oom.jsonl"
            oom_jsonl.write_text(json.dumps(r5) + "\n", encoding="utf-8")
            score_res = subprocess.run(
                [*cli, "score", str(gold_json), f"trunc:{oom_jsonl}"],
                capture_output=True, text=True,
                timeout=120, check=False,
            )
            self.assertEqual(score_res.returncode, 0, score_res.stderr)
            score_metrics = json.loads(score_res.stdout)["workloads"][0]["metrics"]
            self.assertEqual(score_metrics["payload_checked_steps"], 1)
            self.assertEqual(score_metrics["payload_exact_matches"], 0)
            self.assertIsNone(score_metrics["payload_byte_match_rate_pct"])

    def test_controls_cli_reproduces_stock_table(self) -> None:
        capture = ROOT / "captures" / "golden" / "stock-620.73.04.json"
        expected = (ROOT / "captures" / "golden" / "controls.tsv").read_text()
        result = subprocess.run(
            [sys.executable, str(ROOT / "tools/ioctl_capture/replay_diff.py"),
             "controls", str(capture)], capture_output=True, text=True,
            timeout=120, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines()[0], "# cmd\tparams_size\tstatus\tcount")
        self.assertEqual(
            result.stdout.splitlines()[1:],
            [line for line in expected.splitlines() if line and not line.startswith("#")],
        )

    def test_controls_cli_rejects_malformed_input_without_partial_output(self) -> None:
        good = {"kind": "control", "cmd": 1, "size": 4, "status": 0}
        for bad in [dict(good, size=None), dict(good, cmd=True), dict(good, status=-1),
                    {"kind": "control", "cmd": 1, "size": 4}]:
            with self.subTest(bad=bad), tempfile.TemporaryDirectory() as td:
                path = Path(td) / "golden.json"
                path.write_text(json.dumps({"workloads": {"sample": [good, bad]}}))
                result = subprocess.run(
                    [sys.executable, str(ROOT / "tools/ioctl_capture/replay_diff.py"),
                     "controls", str(path)], capture_output=True, text=True,
                    timeout=120, check=False,
                )
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertIn("sample: incomplete RM control record", result.stderr)

    def test_golden_controls_tsv_matches_stock_capture(self) -> None:
        capture = ROOT / "captures" / "golden" / "stock-620.73.04.json"
        tsv = ROOT / "captures" / "golden" / "controls.tsv"
        expected = _group_capture_controls(capture)
        self.assertGreater(len(expected), 0)
        mismatches = _diff_controls_tsv(capture, tsv)
        self.assertEqual(mismatches, [], "\n".join(mismatches))

    def test_controls_tsv_detects_missing_or_altered_counts(self) -> None:
        capture = ROOT / "captures" / "golden" / "stock-620.73.04.json"
        tsv = ROOT / "captures" / "golden" / "controls.tsv"
        lines = tsv.read_text(encoding="utf-8").splitlines()
        first_data_idx = next(i for i, line in enumerate(lines) if line.strip() and not line.lstrip().startswith("#"))
        first_cols = lines[first_data_idx].split("\t")
        first_cmd = first_cols[0]

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)

            # Dropping a row from controls.tsv must fail and identify the missing command.
            dropped = root / "dropped.tsv"
            dropped.write_text(
                "\n".join(lines[:first_data_idx] + lines[first_data_idx + 1 :]) + "\n",
                encoding="utf-8",
            )
            mismatches = _diff_controls_tsv(capture, dropped)
            self.assertEqual(len(mismatches), 1)
            self.assertIn(f"cmd={first_cmd}", mismatches[0])
            self.assertIn("actual count=0", mismatches[0])

            # Changing a count by one must fail and report both expected and actual counts.
            altered = root / "altered.tsv"
            orig_count = int(first_cols[3], 0)
            altered_cols = [*first_cols[:3], str(orig_count + 1)]
            altered_lines = list(lines)
            altered_lines[first_data_idx] = "\t".join(altered_cols)
            altered.write_text("\n".join(altered_lines) + "\n", encoding="utf-8")
            mismatches = _diff_controls_tsv(capture, altered)
            self.assertEqual(len(mismatches), 1)
            self.assertIn(f"cmd={first_cmd}", mismatches[0])
            self.assertIn(f"expected count={orig_count}", mismatches[0])
            self.assertIn(f"actual count={orig_count + 1}", mismatches[0])


class CaptureOutputTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Build once. Run each probe in a fresh process with its own fork
        # handlers, mocked ioctl, output directory and resource limits.
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        root = Path(tmp.name)
        tools = ROOT / "tools/ioctl_capture"
        (root / "rm_alloc_param_sizes.rs").write_bytes((tools / "rm_alloc_param_sizes.rs").read_bytes())
        source = root / "probe.rs"
        source.write_text((tools / "nv_ioctl_capture.rs").read_text() + "\n" +
                          Path(__file__).with_name("ioctl_capture_probe.rs").read_text())
        cls.probe = root / "capture-probe"
        subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2024", "-O",
                        "-D", "warnings", source, "-o", cls.probe], check=True, timeout=120)

    def run_probe(self, case, out="out.jsonl", expected=0):
        with tempfile.TemporaryDirectory() as td:
            path = str(Path(td) / out)
            if case == "expand" and expected == 3:
                path = td + "/" + "d" * (4090 - len(td)) + "/%c"
            env = dict(os.environ, NV_CAPTURE_OUT=path)
            result = subprocess.run([self.probe, case], env=env, cwd=td, timeout=30,
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, expected, result.stderr[-1000:])
            if case == "expand" and expected == 0:
                self.assertEqual(len(list(Path(td).glob("cap-*.jsonl"))), 1)
            return result

    def test_output_path_expansion_refuses_truncation(self):
        self.run_probe("expand", "cap-%p.jsonl")
        over = self.run_probe("expand", expected=3)
        self.assertIn("expands past 4095 bytes", over.stderr)

    def test_child_opens_its_own_file_on_first_ioctl(self):
        self.run_probe("child", "out-%p.jsonl")

    def test_stderr_redirect_does_not_redirect_capture(self):
        self.run_probe("stderr")

    def test_stderr_pipe_accepts_a_record_larger_than_its_capacity(self):
        result = self.run_probe("pipe")
        self.assertEqual([len(json.loads(line)["pout"]) for line in result.stderr.splitlines()], [2 * 67396] * 2)

    def test_a_partial_append_is_removed_before_the_next_record(self):
        result = self.run_probe("refuse")
        self.assertEqual(result.stderr.count("capture write failed"), 1)
        pid, line = result.stdout.splitlines()
        child = json.loads(line)
        self.assertEqual((child["tid"], child["seq"], child["rc"]), (int(pid), 0, -1))
        result = self.run_probe("rollback")
        self.assertEqual(result.stderr.count("capture write failed"), 1)
        self.assertEqual([json.loads(line)["rc"] for line in result.stdout.splitlines()], [-1, -1])

    def test_fork_during_a_stalled_record_drops_only_the_capture_fd(self):
        self.run_probe("stall")

    def test_record_reopen_refuses_a_replacement_or_symlink(self):
        self.run_probe("replace")

    def test_metadata_failure_closes_the_record_descriptor(self):
        self.run_probe("metadata")

    def test_process_name_cannot_expand_to_a_parent_directory(self):
        self.run_probe("comm", "%c/out.jsonl")

    def test_no_capture_descriptor_survives_a_record_or_fork(self):
        self.run_probe("reuse")

    def test_a_shared_file_gets_no_record_without_the_lock(self):
        self.assertIn("not capturing", self.run_probe("unsupported").stderr)
        self.run_probe("unsupported", "out-%p.jsonl", expected=1)

    def test_a_fork_does_not_wait_for_another_process_that_holds_the_file_lock(self):
        self.run_probe("held")

    def test_a_file_lock_that_stays_held_costs_records_not_the_program(self):
        self.assertEqual(self.run_probe("timeout").stderr.count("not capturing"), 1)

    def test_settings_of_the_parent_do_not_outlive_a_changed_environment(self):
        self.run_probe("settings", "out-%p.jsonl")

    def test_capture_stream_is_close_on_exec(self):
        self.run_probe("cloexec")


class RmAllocParamSizeTests(unittest.TestCase):
    def test_rm_alloc_zero_params_size_uses_class_size(self):
        from native_fixture import run_rust

        sizes = ROOT / "tools/ioctl_capture/rm_alloc_param_sizes.rs"
        run_rust(f'#[path = "{sizes}"] mod rm_alloc_param_sizes;\n' + """
use rm_alloc_param_sizes::for_class;
fn main() {
    for (class, r580, r620) in [
        (0x80, 56, 56), (0x40, 128, 128), (0xc36f, 368, 376), (0x503b, 72, 88),
        (0xffffffff, 0, 0), (0x900e, 0, 0)
    ] {
        assert_eq!(for_class(class, None), r580.min(r620));
        assert_eq!(for_class(class, Some("580")), r580);
        assert_eq!(for_class(class, Some("620")), r620);
    }
}
""")


    def test_the_table_is_the_620_class_sizes_with_580_for_the_rest(self):
        row = re.compile(r"class: 0x([0-9a-f]+),\s*internal_class: 0x[0-9a-f]+,\s*parameter_size: (\d+),")

        def sizes(path):
            found = {int(c, 16): int(n) for c, n in row.findall((ROOT / path).read_text())}
            self.assertGreater(len(found), 200, path)
            return found

        r580 = sizes("src/nvidia/src/resources.rs")
        want = r580 | sizes("src/nvidia/src/profile/v620_85_02/tables.rs")
        text = (ROOT / "tools/ioctl_capture/rm_alloc_param_sizes.rs").read_text()
        rows = [(int(c, 16), int(n), int(o)) for c, n, o in re.findall(r"\(0x([0-9a-f]+), (\d+), (\d+)\)", text)]
        # sorted, for the binary search
        self.assertEqual(rows, sorted((c, n, r580[c] if r580.get(c, n) != n else 0) for c, n in want.items() if n))


if __name__ == "__main__":
    unittest.main()
