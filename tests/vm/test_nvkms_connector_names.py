"""Exercise the connector indices and names returned by the standalone NVKMS query handlers."""

from pathlib import Path
import subprocess
import tempfile
import sys
import unittest

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402

ROOT = KERNEL / "nvidia-modeset"


def query_fixture():
    queries = (ROOT / "nvkms_queries_native.rs").read_text()
    backend = (ROOT / "modeset_backend_native.rs").read_text()
    return (f'#![allow(dead_code, non_upper_case_globals)]\n#[path="{ROOT}/modeset_connector_abi.rs"] mod connector;\n'
            + r"""
use connector::*;
use core::{cell::RefCell, mem::MaybeUninit};
const HEADER_SIZE: usize = 12;
const EINVAL: i32 = -22;
type Status<T=()> = Result<T, i32>;
struct StandaloneDisplay { connectors: Vec<Connector>, count: usize }
#[derive(Clone, Copy)]
struct Device { display: *const StandaloneDisplay }
struct State(StandaloneDisplay);
impl State {
    fn device(&self, handle: u32) -> Option<Device> {
        (handle == 1).then_some(Device { display: &self.0 })
    }
}
struct File(State);
impl File {
    fn new(connectors: Vec<Connector>) -> Self {
        Self(State(StandaloneDisplay { count: connectors.len(), connectors }))
    }
    fn with_state<T>(&self, f: impl FnOnce(&State) -> T) -> T { f(&self.0) }
}
struct Request { size: u32, selector: u32, reply: RefCell<Vec<u32>> }
impl Request {
    fn new(size: u32, selector: u32) -> Self {
        Self { size, selector, reply: RefCell::default() }
    }
    fn exact(&self, n: u32) -> Status { assert_eq!(self.size, n); Ok(()) }
    fn read(&self) -> Status<[u32; 3]> { Ok([1, 1, self.selector]) }
    fn write(&self, offset: usize, words: &[u32]) -> Status {
        assert_eq!(offset, HEADER_SIZE);
        assert_eq!(offset + size_of_val(words), self.size as usize);
        *self.reply.borrow_mut() = words.to_vec();
        Ok(())
    }
}
const nv_rs_nvkms_validate_query_connector_static_data: u32 = 44;
const nv_rs_nvkms_validate_query_dpy_static_data: u32 = 92;
fn validate(request: &Request, size: u32, _: [u32; 3]) -> Status { request.exact(size) }
"""
            + "unsafe " + function(backend, "kms_standalone_connector")
            + "unsafe " + function(backend, "kms_standalone_connector_index")
            + "\n".join(function(queries, f) for f in (
                "display_device", "lookup", "connector_static", "dpy_static", "display_name",
                "connector_digital_signal",
            )))


class ConnectorNamesTests(unittest.TestCase):
    def test_connector_ordinal_and_display_name(self):
        run_rust_case(query_fixture() + r"""
fn main() {
    // A DP++ port has two display IDs. Each gets a separate DP ordinal,
    // and only the display speaking DisplayPort has isDP set.
    let kinds = [HDMI, DP, DP, VGA, EDP, DP, DVI, HDMI];
    let physical = [2, 9, u32::MAX, 8, 10, 9, 12, 9];
    let location = [3, 11, u32::MAX, 8, 10, 11, 12, 9];
    let legacy = [0, 1, 2, 0, 3, 4, 5, 6];
    let typed = [0, 0, 1, 0, 2, 3, 0, 1];
    let names = ["HDMI-0", "DP-0", "DP-1", "VGA-0", "DP-2", "DP-3", "DVI-D-0", "HDMI-1"];
    let signals = [2, 3, 3, 0, 3, 2, 2, 2];
    let is_dp = [0, 1, 1, 0, 1, 0, 0, 0];
    let mut file = File::new((0..8).map(|i| Connector {
        dpy_id: 1 << i, physical_index: physical[i], physical_location: location[i],
        connector_type: kinds[i], connected: 1, output: OutputResource {
            kind: [2, 2, 0, 1, 2, 2, 2, 2][i],
            protocol: [1, 8, u32::MAX, 0, 9, 1, 1, 1][i], location: 0,
        }, ..Connector::default()
    }).collect());
    for i in 0..8 {
        let request = Request::new(44, i as u32 + 1);
        connector_static(&file, &request).unwrap();
        let reply = request.reply.borrow();
        assert_eq!(reply[0], 1 << i);
        assert_eq!(reply[1].to_ne_bytes(), [is_dp[i], 0, 1, 0]);
        assert_eq!((reply[2], reply[4], reply[5]), (legacy[i], typed[i], signals[i]));
        assert_eq!(reply[6], if i == 2 { i as u32 } else {physical[i]});
        assert_eq!(reply[7], if i == 2 { 0 } else {location[i]});
        for monitor in ["", "ABCDEFGHIJKLM"] {
            let mut name = [0u8; 128];
            display_name(&mut name, kinds[i], reply[4], monitor.as_bytes());
            let expected = if monitor.is_empty() { names[i].to_owned() }
                else { format!("{monitor} ({})", names[i]) };
            assert_eq!(&name[..=expected.len()], format!("{expected}\0").as_bytes());
        }
    }
    assert_eq!(connector_digital_signal(&file.0, 1, 1, 1 << 5).unwrap().1, 1);
    for (kind, signal) in [(2, 1), (3, 2), (5, 4)] {
        file.0.0.connectors[0].output = OutputResource {kind, protocol: 0, location: 1};
        let request = Request::new(44, 1);
        connector_static(&file, &request).unwrap();
        let reply = request.reply.borrow();
        assert_eq!(reply[1].to_ne_bytes(), [0, u8::from(kind == 2), 0, 0]);
        assert_eq!(reply[5], signal);
    }
}
""", "connector_ordinal_and_display_name")


class NativeR620(unittest.TestCase):
    def test_dynamic_reply_layout(self):
        wire = ROOT / "nvkms_wire.rs"
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "layout.rs"
            path.write_text(f'const EINVAL:i32 = -22; #[path="{wire}"] mod wire;')
            binary = path.with_suffix("")
            subprocess.run(["rustc", "--edition=2024", "--test", path, "-o", binary], check=True)
            result = run_probe(
                binary, "connector_dynamic_reply_layout",
                args=("wire::tests::wire_offsets_and_sizes_match_both_releases", "--exact"),
                capture_output=True, text=True,
            )
            self.assertIn("1 passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
