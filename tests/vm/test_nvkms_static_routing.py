"""Exercise the stock-format QUERY_DPY_STATIC_DATA reply without a KMS device."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_nvkms_connector_names import query_fixture, run_rust_case  # noqa: E402


class StaticRoutingTests(unittest.TestCase):
    def test_return_cached_display_routing(self):
        run_rust_case(query_fixture() + r"""
fn main() {
    // ABI v6 plus the pure Rust CA7D boot route.
    assert_eq!(size_of::<Connector>(), 44);
    let mut file = File::new(vec![Connector::default(), Connector {
        dpy_id: 4, possible_heads: 5, internal: 1, display_type: 2,
        boot_head_mask: 1, ..Connector::default()
    }]);
    let request = Request::new(92, 4);
    dpy_static(&file, &request, Abi::R580).unwrap();
    {
        let reply = request.reply.borrow();
        assert_eq!((reply[0], reply[1], reply[18], reply[19]), (2, 2, 1, 5));
    }
    let ci = &mut file.0.0.connectors[1];
    ci.internal = 0;
    ci.is_dp_mst = 1;
    ci.possible_heads = 2;
    dpy_static(&file, &request, Abi::R580).unwrap();
    let reply = request.reply.borrow();
    assert_eq!((reply[18], reply[19]), (0x100, 2));
    for abi in [Abi::R615, Abi::R620] {
        let mut request = Request::new(96, 4 | 8);
        request.display = 0;
        if abi == Abi::R615 {
            assert_eq!(dpy_static(&file, &request, abi), Err(EINVAL));
            request.display = 1;
        }
        dpy_static(&file, &request, abi).unwrap();
        let reply = request.reply.borrow();
        assert_eq!((reply[0], reply[18], reply[19], reply[20]), (2, 0x100, 2, 0));
    }
    assert_eq!(dpy_static(&file, &Request::new(92, 8), Abi::R580), Err(EINVAL));
}
""", "return_cached_display_routing")


if __name__ == "__main__":
    unittest.main()
