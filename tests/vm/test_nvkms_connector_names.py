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
            + f'#[path="{ROOT}/nvkms_wire.rs"] mod wire;\n'
            + r"""
use connector::*;
use wire::Abi;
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
struct Request { address:u64, display:u32, size: u32, selector: u32, reply: RefCell<Vec<u32>> }
impl Request {
    fn new(size: u32, selector: u32) -> Self {
        Self { address:4096, display:1, size, selector, reply: RefCell::default() }
    }
    fn exact(&self, n: u32) -> Status { assert_eq!(self.size, n); Ok(()) }
    fn read<T:From<[u32;3]>>(&self) -> Status<T> { Ok([1, self.display, self.selector].into()) }
    fn write(&self, offset: usize, words: &[u32]) -> Status {
        assert_eq!(offset, HEADER_SIZE);
        assert_eq!(offset + size_of_val(words), self.size as usize);
        *self.reply.borrow_mut() = words.to_vec();
        Ok(())
    }
}
const nv_rs_nvkms_validate_query_connector_static_data: u32 = 44;

fn validate(request: &Request, size: u32, _: [u32; 3]) -> Status { request.exact(size) }
"""
            + "impl StandaloneDisplay {" + function(backend, "connector_by_mask", "    ") + "}"
            + "unsafe " + function(backend, "kms_standalone_connector")
            + "unsafe " + function(backend, "kms_standalone_connector_index")
            + "mod static_query { use super::*; pub(super) " + function(queries, "dpy_static") + "} use static_query::dpy_static;"
            + "\n".join(function(queries, f).replace("super::wire::Abi", "wire::Abi") for f in (
                "display_device", "lookup", "connector_static", "display_name",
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
        connector_static(&file, &request, Abi::R580).unwrap();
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
        connector_static(&file, &request, Abi::R580).unwrap();
        let reply = request.reply.borrow();
        assert_eq!(reply[1].to_ne_bytes(), [0, u8::from(kind == 2), 0, 0]);
        assert_eq!(reply[5], signal);
    }
}
""", "connector_ordinal_and_display_name")


def dynamic_fixture():
    queries = (ROOT / "nvkms_queries_native.rs").read_text()
    backend = (ROOT / "modeset_backend_native.rs").read_text()
    modes = (ROOT / "nvkms_modes_native.rs").read_text()
    return (f'#![allow(dead_code, unused_imports)]\n#[path="{ROOT}/modeset_connector_abi.rs"] mod connector;\n'
            + f'#[path="{ROOT}/nvkms_wire.rs"] mod wire;\n'
            + r"""
use connector::*;
use std::{cell::Cell, fmt::{self, Write}};
use wire::Abi;
const ENOMEM:i32 = -12;
const EINVAL:i32 = -22;
const GFP_KERNEL:usize = 0;
type Status<T=()> = Result<T,i32>;

thread_local! {
    static LOCK:Cell<bool> = Cell::new(false);
    static RETIRING:Cell<bool> = Cell::new(false);
    static PIN:Cell<bool> = Cell::new(false);
    static EDID:Cell<u32> = Cell::new(0);
}
struct StandaloneDisplay { connectors:Vec<Connector>, count:usize }
impl StandaloneDisplay {
""" + function(backend, "connector_by_mask", "    ") + function(backend, "dpy_by_mask", "    ") + r"""
}
type Display = StandaloneDisplay;
struct Device { display:*const Display, heads:u32 }
struct State { display:StandaloneDisplay, heads:u32 }
impl State {
    fn device(&self, handle:u32) -> Option<Device> {
        (handle == 1).then_some(Device{display:&self.display, heads:self.heads})
    }
}
struct File(State);
impl File {
    fn with_state<T>(&self, f:impl FnOnce(&State)->T)->T {
        assert!(!LOCK.replace(true));
        let result=f(&self.0);
        assert!(LOCK.replace(false));
        result
    }
}
struct RetainedDevice;
impl RetainedDevice {
    fn core_class(&self)->u32{unreachable!()}
    fn output_valid(&self, _: &Connector, _: &[u8], _: &[u8;16], _: u32)->bool {unreachable!()}
    unsafe fn retain(_: *const Display) -> Option<Self> {
        assert!(LOCK.get());
        if RETIRING.get() { return None; }
        assert!(!PIN.replace(true));
        Some(Self)
    }
    fn read(&self, dpy:u32, _: &mut [u8]) -> u32 {
        assert!(PIN.get() && !LOCK.get());
        assert_eq!(EDID.replace(dpy),0);
        0
    }
}
impl Drop for RetainedDevice {
    fn drop(&mut self){ assert!(PIN.replace(false)); }
}
struct KBox<T>(T);
type KVBox<T> = KBox<T>;
impl<const N:usize> KBox<[u8;N]> {
    fn zeroed(_:usize)->Result<Box<[u8;N]>,()> {Ok(Box::new([0;N]))}
}
struct UserPtr;
impl UserPtr {
    fn from_addr(_:usize)->Self{Self}
    fn wrapping_byte_add(self,_:usize)->Self{self}
}
struct UserSlice;
struct Error;
impl Error {fn to_errno(self)->i32{EINVAL}}
impl UserSlice {
    fn new(_:UserPtr,_:usize)->Self{Self}
    fn reader(self)->Self{self}
    fn read_slice(&self,_:&mut [u8])->Result<(),Error> {
        assert!(!LOCK.get() && !PIN.get());Ok(())
    }
    fn write_slice(&self,_:&[u8])->Result<(),Error> {Ok(())}
}
struct Request {address:u64, size:u32, input:[u8;224], end:Cell<bool>}
impl Request {
    fn exact(&self,n:u32)->Status {if n==self.size{Ok(())}else{Err(EINVAL)}}
    fn read<T>(&self)->Status<T> {
        assert!(!LOCK.get() && !PIN.get());
        assert!(std::mem::size_of::<T>()<=self.input.len());
        // The two query request types have only integer fields.
        Ok(unsafe {self.input.as_ptr().cast::<T>().read_unaligned()})
    }
    fn writer(&self,offset:usize,size:usize)->UserSlice {
        assert_eq!(offset+size,self.size as usize);
        assert!(!LOCK.get() && !PIN.get());
        UserSlice
    }
    fn write(&self,offset:usize,bytes:&[u8])->Status {
        assert_eq!(offset+bytes.len(),self.size as usize);
        assert!(!LOCK.get() && !PIN.get());
        self.end.set(bytes[0]==1);Ok(())
    }
}
mod queries {
use super::*;
const EDID_OVERRIDE:usize=22;
const DYNAMIC_REPLY:usize=0x818;
const MAX_DYNAMIC_SIZE:usize=0x8918;
pub const EDID_CAPACITY:usize=2048;
fn nv_rs_nvkms_edid_base_valid(_:&[u8])->bool{false}
fn nv_rs_nvkms_edid_name(_:&[u8],_:&mut [u8;14])->usize{0}
""" + function(queries, "display_device") + function(queries, "display_name")
            + "pub(super) " + function(queries, "query_dpy")
            + "pub(super) " + function(queries, "dpy_dynamic") + r"""
}
mod modes {
use super::*;
use wire::protocol;
#[repr(C)]
struct Validation([u8; 176]);
impl Validation {
    fn accepts(&self,_:&NvkmsModeTiming,_:&StockTiming)->bool{false}
    fn resolve(&mut self,_:&[u8],_:&mut [u8]) {unreachable!()}
    fn usage(&self,_:u32,_:&mut [u8]) {unreachable!()}
}
struct InfoRequest;
impl InfoRequest {
    fn parse(_: [u8;16])->Status<Self>{Ok(Self)}
    fn write(&self,_:&StockTiming,_:bool,_:bool,_:bool)->Status<u32>{unreachable!()}
}
const MODE_FLAG_INTERLACE:u32=16;
#[repr(C)]
""" + modes[modes.index("struct IndexRequest<"):modes.index("// SAFETY: Every field consists", modes.index("struct IndexRequest<"))]
            + r"""
#[derive(Default)]
struct NvkmsModeTiming {pixel_clock_khz:u32,preferred:u8,source:u8,cta_vic:u8,flags:u32,hdisplay:u32,vdisplay:u32,refresh_mhz:u32}
struct StockTiming;
impl StockTiming {
    fn encode(_:&NvkmsModeTiming)->Self{Self}
    fn as_bytes(&self)->&[u8]{unreachable!()}
}
fn nv_rs_nvkms_mode_from_edid(_:&[u8],mode:u32)->Option<NvkmsModeTiming> {
    assert_eq!(mode,19);
    None
}
""" + modes[modes.index("struct CText"):modes.index("struct InfoRequest")]
            + "pub(super) " + function(modes, "index") + r"""
}
fn check(file:&File, abi:Abi, ids:[u32;3], selected:Option<u32>) {
    let mut req=Request {address:4096,size:(0x818+abi.dynamic_layout().0) as u32,
                         input:[0;224],end:Cell::new(false)};
    for (i,id) in ids.into_iter().enumerate() {
        req.input[4*i..4*i+4].copy_from_slice(&id.to_ne_bytes());
    }
    let rc=selected.map(|_|()).ok_or(EINVAL);
    assert_eq!(queries::dpy_dynamic(file,&req,abi),rc);
    assert_eq!(EDID.replace(0),selected.unwrap_or(0));
    assert!(!PIN.get());
    // An override must still reject a retiring display and must not hold
    // its reference during a user copy.
    req.input[14]=1;req.input[20]=128;
    assert_eq!(queries::dpy_dynamic(file,&req,abi),rc);
    assert_eq!(EDID.replace(0),0);
    assert!(!PIN.get());
    req.input[14]=0;req.input[20]=0;
    req.size=abi.mode_request() as u32 + 512;
    let index=abi.mode_request()-20;
    req.input[index..index+4].copy_from_slice(&19u32.to_ne_bytes());
    assert_eq!(modes::index(file,&req,abi),rc);
    assert_eq!(EDID.replace(0),selected.unwrap_or(0));
    assert_eq!(req.end.get(),selected.is_some());
    assert!(!PIN.get());
}
fn main() {
    let connectors=[128,1,2].into_iter().map(|dpy_id| Connector {
        dpy_id,connected:1,connector_type:HDMI,..Connector::default()
    }).collect();
    let mut file=File(State{display:StandaloneDisplay{connectors,count:3},heads:4});
    for abi in [Abi::R580,Abi::R615,Abi::R620] {
        check(&file,abi,[1,1,128],Some(128));
        check(&file,abi,[1,0,128],(abi==Abi::R620).then_some(128));
        check(&file,abi,[1,u32::MAX,1],(abi==Abi::R620).then_some(1));
        check(&file,abi,[1,1,3],Some(1));
        check(&file,abi,[1,1,129],Some(128)); // connector order beats bit order
        check(&file,abi,[1,1,256|128],Some(128));
        for ids in [[1,1,256],[2,1,1],[1,1,0],[0,1,1]] {check(&file,abi,ids,None);}
        RETIRING.set(true);
        check(&file,abi,[1,1,1],None);
        RETIRING.set(false);
        file.0.heads=0;
        check(&file,abi,[1,1,1],None);
        file.0.heads=4;
    }
}
""")


class NativeR620(unittest.TestCase):
    def test_display_mask_and_live_device_selection(self):
        run_rust_case(dynamic_fixture(), "nvkms_display_mask_and_live_device")

    def test_dynamic_reply_layout(self):
        wire = ROOT / "nvkms_wire.rs"
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "layout.rs"
            path.write_text(f'const EINVAL:i32 = -22; #[path="{wire}"] mod wire;')
            binary = path.with_suffix("")
            subprocess.run(["rustc", "--edition=2024", "--test", path, "-o", binary], check=True, timeout=60)
            result = run_probe(
                binary, "connector_dynamic_reply_layout",
                args=("wire::tests::wire_offsets_and_sizes_match_both_releases", "--exact"),
                capture_output=True, text=True,
            )
            self.assertIn("1 passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
