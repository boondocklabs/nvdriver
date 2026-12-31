"""Run the native modeset's SOR query and commit dispatch against mock RM replies."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

MODESET = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset"

# Keep the production OutputResource decoder and pushbuffer requests. The mock
# verifies their command IDs and packet widths before supplying a response.
MOCK = r'''
use std::cell::RefCell;
use connector::{DP, DVI, EDP, HDMI};
mod backend { pub(crate) use crate::connector; }
#[cfg(nv_rs_modeset_unified)]
use backend as modeset_connectors_native;

#[derive(Debug, PartialEq, Eq)]
enum Call { Query, Enable, Disable, Frl(u32), Aux, Dp }
use Call::*;

#[derive(Default)]
struct Mock {
    protocol: u32,
    query_error: bool,
    train_error: bool,
    calls: Vec<Call>,
}
thread_local! { static RM: RefCell<Mock> = RefCell::default(); }

fn control(client: u32, cmd: u32, params: &mut [u32]) -> u32 {
    assert_eq!(client, 1);
    RM.with_borrow_mut(|rm| match cmd {
        0x0073_028b => {
            assert_eq!(params.len(), 14);
            assert_eq!(params[1], 4);
            rm.calls.push(Query);
            params[3] = 2;
            params[4] = rm.protocol;
            u32::from(rm.query_error)
        }
        0x0073_029a => {
            assert_eq!(params, [0, 4, params[2], 0]);
            rm.calls.push(Frl(params[2]));
            u32::from(rm.train_error)
        }
        _ => panic!("unexpected RM control {cmd:#x}"),
    })
}

const EIO: i32 = -5;
struct Commit { display: u32, connector_type: u32, head: u32 }
struct FirmwareHandover { other_heads_busy: bool }
struct Display { dp: Sinks, caps: Caps }
struct Caps;
impl Caps { fn uses_gmc_abi(&self) -> bool { false } }
struct Sinks;
struct Sink;
impl Sinks { fn load(&self, id: u32) -> Sink { assert_eq!(id, 4); Sink } }
impl Display {
    fn with_aux<T>(&self, id: u32, run: impl FnOnce() -> T) -> T {
        assert_eq!(id, 4);
        RM.with_borrow_mut(|rm| rm.calls.push(Aux));
        run()
    }
}
mod hdmi {
    pub(super) fn publish(_: &super::Display, id: u32, _: u64, _: bool) -> Result<(), i32> {
        assert_eq!(id, 4);
        Ok(())
    }
}
mod dp_power {
    pub(super) fn wake_before_training(_: &super::Display, _: u32, _: bool) -> bool { true }
}
fn kms_enable_hdmi_native(client: u32, display: u32, enable: bool) -> bool {
    assert_eq!((client, display), (1, 4));
    RM.with_borrow_mut(|rm| rm.calls.push(if enable { Enable } else { Disable }));
    true
}
fn kms_train_dp_native(
    _: Sink, client: u32, display: u32, sor: u32, head: u32, pixel_clock: u32,
    deep_color: bool, _: bool, _: Option<(&Display, bool)>,
) -> Option<bool> {
    assert_eq!((client, display, sor, head, pixel_clock), (1, 4, 2, 0, 148_500_000));
    RM.with_borrow_mut(|rm| {
        rm.calls.push(Dp);
        (!rm.train_error).then_some(deep_color)
    })
}

mod pushbuffer {
    use super::control;
    // INSERT_PUSHBUFFER
}
use pushbuffer::*;

fn setup(port: u32, tmds_hz: u64) -> Result<(u32, bool), i32> {
    let client = 1;
    let display = &Display { dp: Sinks, caps: Caps };
    let commit = &Commit { display: 4, connector_type: port, head: 0 };
    let sor = 2;
    let deep_color = false;
    let pixel_clock = 148_500_000;
    let handover: Option<FirmwareHandover> = None;
    // INSERT_DISPATCH
    Ok((protocol, deep_color))
}

fn exercise(port: u32, hz: u64, mock: Mock, result: Result<u32, i32>, calls: &[Call]) {
    RM.replace(mock);
    assert_eq!(setup(port, hz), result.map(|p| (p, false)));
    RM.with_borrow(|rm| assert_eq!(rm.calls, calls));
}

#[test]
fn dual_mode_ports_train_only_for_a_dp_wire_protocol() {
    for port in [DP, EDP] {
        for protocol in [1, 2, 5, 8, 9] {
            let calls: &[Call] = if protocol >= 8 { &[Query, Aux, Dp] } else { &[Query] };
            exercise(port, 148_500_000, Mock { protocol, ..Mock::default() }, Ok(protocol), calls);
        }
    }
    exercise(DVI, 148_500_000, Mock { protocol: 1, ..Mock::default() }, Ok(1), &[Query]);
}

#[test]
fn hdmi_uses_frl_only_above_the_tmds_limit() {
    for hz in [148_500_000, 600_000_000] {
        exercise(HDMI, hz, Mock { protocol: 1, ..Mock::default() }, Ok(1), &[Query, Aux, Enable]);
    }
    for (hz, rate) in [(600_000_001, 3), (800_000_000, 3), (880_000_001, 4),
                       (1_180_000_001, 5), (1_480_000_001, 6)] {
        exercise(HDMI, hz, Mock::default(), Ok(0xc), &[Aux, Enable, Frl(rate)]);
    }
    exercise(HDMI, 800_000_000, Mock { train_error: true, ..Mock::default() },
             Err(EIO), &[Aux, Enable, Frl(3), Disable]);
}

#[test]
fn failed_training_aborts_and_missing_or_information_uses_the_connector() {
    let hz = 148_500_000;
    exercise(DP, hz, Mock { protocol: 8, train_error: true, ..Mock::default() },
             Err(EIO), &[Query, Aux, Dp]);
    exercise(DP, hz, Mock { protocol: 1, train_error: true, ..Mock::default() }, Ok(1), &[Query]);
    exercise(DP, hz, Mock { protocol: 1, query_error: true, ..Mock::default() },
             Ok(8), &[Query, Aux, Dp]);
    exercise(EDP, hz, Mock { protocol: 0xff, ..Mock::default() }, Ok(8), &[Query, Aux, Dp]);
}
'''


class OutputProtocolTests(unittest.TestCase):
    def test_selected_transport_controls_dp_training(self):
        push = (MODESET / "modeset_pushbuffer_native.rs").read_text()
        commit = (MODESET / "modeset_hw_commit_native.rs").read_text()
        start = push.index("pub(super) const HDMI_FRL:")
        end = push.index("\n}", push.index("fn kms_train_hdmi_frl(", start)) + 2
        fallback = push.index("pub(super) fn kms_sor_protocol_for_conn(")
        protocol = push[start:end] + "\n" + push[fallback:push.index("\n}", fallback) + 2]
        # Take only the link setup from the actual commit. The subsequent
        # channel writes require a live display and do not select the link.
        start = commit.index("let mut deep_color = deep_color;", commit.index("fn core_channel("))
        end = commit.index("let wb = CORE_WIN_SET_CTRL_BASE", start)
        abi = json.dumps(str(MODESET / "modeset_connector_abi.rs"))
        program = f'#[allow(dead_code)] #[path = "{MODESET}/hdmi_sink.rs"] mod hdmi_sink;\n' + f"#[allow(dead_code)] #[path = {abi}] mod connector;\n" + MOCK
        program = program.replace("// INSERT_PUSHBUFFER", protocol).replace("// INSERT_DISPATCH", commit[start:end])
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "protocol"
            for flags in ([], ["--cfg", "nv_rs_modeset_unified"]):
                with self.subTest(flags=flags):
                    subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2021", "--test", "-Dwarnings",
                                    *flags, "-", "-o", binary], input=program, text=True, check=True)
                    run_probe(binary, "modeset_output_protocol", cwd=tmp, timeout=10)


if __name__ == "__main__":
    unittest.main()
