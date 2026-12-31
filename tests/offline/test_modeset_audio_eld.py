"""Compile and exercise the native Rust audio implementation on the host."""
import unittest
from pathlib import Path

from native_fixture import KERNEL, run_rust_case


class ModesetAudioEldTests(unittest.TestCase):
    def test_eld_max_freq_and_modeset_rm_sequence(self):
        fixture = Path(__file__).with_name("native_display") / "audio.rs"
        program = fixture.read_text().replace("../../../kernel-open/", f"{KERNEL}/")
        run_rust_case(program, "modeset_eld_max_freq_and_modeset_rm_sequence")

    def test_hdmi_packets_after_modeset_before_audio(self):
        directory = KERNEL / "nvidia-modeset"
        source = (directory / "modeset_hw_commit_native.rs").read_text()
        commit = source[source.index("fn kms_hw_commit_head_native("):]
        steps = ["if needs_modeset &&", "match core_channel(",
                 "if commit.connector_type == HDMI && display.caps.is_gsp_rm != 0",
                 "hdmi::send(", "} else if state.cursor", "audio.update("]
        indices = [commit.index(step) for step in steps]
        self.assertEqual(indices, sorted(indices))
        self.assertEqual(commit.count("hdmi::send("), 1)
        fixture = Path(__file__).with_name("native_display") / "hdmi.rs"
        core = source.split("fn core_channel(", 1)[1].split("\n}", 1)[0]
        last_update = core[core.rindex("stream.emit(&[(CORE_UPDATE"):core.index("Ok(sor)")]
        packets = commit[commit.index(steps[2]):commit.index("// SOR_SET_CTRL assigned")]
        audio = commit[commit.index("if state.active && display.h_client"):commit.index("let mut wait = None;")]
        policy = source[source.index("fn needs_core_idle("):source.index("fn core_channel(")]
        program = (f'#[path = "{directory}/hdmi_sink.rs"] mod hdmi_sink;\n'
                   'const EIO: i32 = -5;\n'
                   f'#[path = "{directory}/modeset_hdmi.rs"] mod hdmi;\n'
                   f'#[path = "{directory}/modeset_audio.rs"] mod audio;\n'
                   + policy + fixture.read_text())
        program = program.replace("// COMMIT_CORE", last_update + packets).replace("// UPDATE_AUDIO", audio)
        run_rust_case(program, "modeset_hdmi_packets_after_modeset_before_audio")

    def test_core_update_precedes_gsp_dp_audio_and_hdmi_packets(self):
        source = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        core = source.split("fn core_channel(", 1)[1].split("\n}", 1)[0]
        steps = ["stream.kickoff();", "if needs_core_idle(display.caps.is_gsp_rm != 0, "
                 "commit.connector_type, commit.audio_eld[0] != 0)",
                 "wait_idle(stream.control, *stream.put)", "Ok(sor)"]
        order = [core.index(step) for step in steps]
        self.assertEqual(order, sorted(order))
        policy = source[source.index("fn needs_core_idle("):source.index("fn core_channel(")]
        run_rust_case(policy + """
const HDMI: u32 = 2;
const DP: u32 = 1;
fn main() {
    for eld in [true, false] {
        assert!(needs_core_idle(true, HDMI, eld));
        assert_eq!(needs_core_idle(true, DP, eld), eld);
        assert!(!needs_core_idle(true, 99, eld));
        assert!(!needs_core_idle(false, HDMI, eld));
        assert!(!needs_core_idle(false, DP, eld));
    }
}
""", "modeset_core_update_precedes_gsp_dp_audio_and_hdmi_packets")

    def test_audio_dynamic_power_codec_wake(self):
        hda = KERNEL / "nvidia-modeset/modeset_hda.rs"
        program = f'#[path="{hda}"] mod hda;\n' + r"""
extern crate self as kernel;
use audio::Transport;
use std::{ffi::c_void,ptr,sync::Mutex};
static LOG:Mutex<Vec<i32>>=Mutex::new(Vec::new());
fn log(id:i32) { LOG.lock().unwrap().push(id); }
#[macro_export]
macro_rules! container_of { ($p:expr,$t:ty,$f:ident)=>{($p).cast::<$t>()} }
mod audio {
    pub const ELD:u32=7;
    pub trait Transport {
        fn stream(&self,command:u32,params:[u32;3])->bool;
        fn eld(&self,params:[u8;120])->bool;
    }
}
mod pushbuffer {
    pub fn control<T>(client:u32,cmd:u32,_:&mut T)->u32 {
        assert_eq!(cmd,super::audio::ELD);
        super::log(100);
        client
    }
}
struct Display {caps:Caps,h_client:u32}
struct Caps {os_device_ptr:*mut c_void}
#[allow(non_camel_case_types,non_upper_case_globals,dead_code)]
mod bindings {
    use super::*;
    use std::ffi::c_char;
    pub const RPM_GET_PUT:u32=1;
    pub const RPM_ASYNC:u32=2;
    pub const RPM_AUTO:u32=4;
    pub struct bus {pub name:*const c_char}
    unsafe impl Sync for bus {}
    pub static pci_bus_type:bus=bus{name:c"pci".as_ptr()};
    pub static CODEC:bus=bus{name:c"hdaudio".as_ptr()};
    pub struct driver {pub name:*const c_char}
    pub struct Count {pub counter:i32}
    pub struct Power {pub usage_count:Count,pub suspended:bool}
    impl Power {pub fn is_suspended(&self)->bool {self.suspended}}
    pub struct device {
        pub id:i32,pub power:Power,pub driver:*mut driver,pub bus:*const bus,
        pub mutex:bool,pub children:Vec<device>,pub refs:i32,pub fail:bool,
    }
    #[repr(C)]
    pub struct pci_dev {pub dev:device,pub devfn:u32,pub bus:*mut pci_dev,pub class:u32}
    pub fn dev(id:i32)->device {
        device{id,power:Power{usage_count:Count{counter:0},suspended:false},driver:ptr::null_mut(),
            bus:&CODEC,mutex:false,children:vec![],refs:0,fail:false}
    }
    pub unsafe fn pci_get_slot(p:*mut pci_dev,fn_:u32)->*mut pci_dev {
        assert_eq!(fn_,9);
        p
    }
    pub unsafe fn pci_dev_put(_:*mut pci_dev){ log(200); }
    pub unsafe fn mutex_lock(l:*mut bool){assert!(!unsafe {l.replace(true)});}
    pub unsafe fn mutex_unlock(l:*mut bool){assert!(unsafe {l.replace(false)});}
    pub unsafe fn get_device(p:*mut device){unsafe {(*p).refs+=1;}}
    pub unsafe fn put_device(p:*mut device){unsafe {(*p).refs-=1;}}
    pub unsafe fn __pm_runtime_resume(p:*mut device,flags:i32)->i32 {
        assert_eq!(flags,1);
        unsafe {
            (*p).power.usage_count.counter+=1;
            log((*p).id);
            if (*p).fail {-5} else {1}
        }
    }
    pub unsafe fn __pm_runtime_suspend(p:*mut device,flags:i32)->i32 {
        assert_eq!(flags,7);
        unsafe { (*p).power.usage_count.counter-=1; log(-(*p).id); }
        0
    }
    pub unsafe fn device_for_each_child(p:*mut device, data:*mut c_void,
        cb:Option<unsafe extern "C" fn(*mut device,*mut c_void)->i32>)->i32 {
        assert!(!unsafe {(*p).mutex});
        for child in unsafe {&mut (*p).children} {
            if unsafe {cb.unwrap()(child,data)} != 0 {return 1}
        }
        0
    }
}
fn main() {
    use bindings::*;
    let mut driver=driver{name:c"snd_hda_intel".as_ptr()};
    let mut sibling=pci_dev{dev:dev(1),devfn:9,bus:ptr::null_mut(),class:0x040300};
    sibling.dev.driver=&raw mut driver;
    sibling.dev.children=(2..=12).map(dev).collect();
    sibling.dev.children[0].bus=&pci_bus_type;
    sibling.dev.children[1].fail=true;
    let mut gpu=pci_dev{dev:dev(20),devfn:8,bus:&raw mut sibling,class:0x030000};
    gpu.dev.bus=&pci_bus_type;
    let mut d=Display{caps:Caps{os_device_ptr:(&raw mut gpu.dev).cast()},h_client:0};
    for (suspended,wrong_driver,parent_failed,rm_status) in [
        (false,false,false,0),(false,false,false,5),
        (true,false,false,0),(false,true,false,0),(false,false,true,0),
    ] {
        d.h_client=rm_status;
        driver.name=if wrong_driver {c"unrelated"} else {c"snd_hda_intel"}.as_ptr();
        sibling.dev.power.suspended=suspended;
        sibling.dev.fail=parent_failed;
        assert_eq!(d.eld([0;120]),!parent_failed && rm_status==0);
        let events=std::mem::take(&mut *LOG.lock().unwrap());
        let expected=if parent_failed {vec![1,200]}
            else if wrong_driver || (cfg!(CONFIG_PM_SLEEP) && suspended) {vec![1,100,-1,200]}
            else {vec![1,3,4,5,6,7,8,9,10,11,100,-4,-5,-6,-7,-8,-9,-10,-11,-1,200]};
        assert_eq!(events,expected);
        for device in std::iter::once(&sibling.dev).chain(&sibling.dev.children) {
            assert_eq!((device.refs,device.power.usage_count.counter),(0,0));
        }
    }
}
"""
        for cfg in [(), ("CONFIG_PM_SLEEP",)]:
            run_rust_case(program, f"audio_dynamic_power_codec_wake {cfg}", cfg=cfg)
