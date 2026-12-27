"""Exercise native workqueue ownership, failure paths and the final close handoff."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, run_rust


class EventWorkAdapterHostTests(unittest.TestCase):
    def test_event_work_adapter_behavior(self):
        source = (KERNEL / "nvidia/event_work_native.rs").read_text()
        # Linux's procedural pin attributes are unavailable in a host crate.
        # Keep the structs pinned under Box throughout the test.
        body = source[source.index("type Callback"):source.index("// Direct same-crate")]
        body = body.replace("#[no_mangle]", "").replace("#[pin_data]", "").replace("#[pin]", "")
        run_rust(Path(__file__).with_suffix(".rs").read_text() + body)


if __name__ == "__main__":
    unittest.main()
