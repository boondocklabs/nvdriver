"""Exercise RM-managed DisplayPort training without a GPU."""
import unittest

from native_fixture import KERNEL, run_rust_case, function


class SinkTests(unittest.TestCase):
    def test_probe_and_link(self):
        folder = KERNEL / "nvidia-modeset"
        source = (folder / "modeset_pushbuffer_native.rs").read_text()
        run_rust_case(f'#[path = "{folder}/modeset_dp.rs"] mod dp;\n'
                 + function(source, "aux_read") + "\n"
                 + function(source, "probe_sink").replace("super::dp", "crate::dp") + r"""
mod bindings {
    pub unsafe fn msleep(ms: u32) { assert_eq!(ms, 50) }
}
use std::sync::atomic::{AtomicU32,Ordering};
static STEP:AtomicU32=AtomicU32::new(0);
fn control(_:u32, cmd:u32, p:&mut [u32])->u32{
    assert_eq!(p[1],4);
    let step=STEP.fetch_add(1,Ordering::Relaxed);
    if step==5{
        assert_eq!(cmd,0x731140);
        p[2]=2<<26;
        return 0
    }
    assert_eq!((cmd,p[3]),(0x731341,9));
    match step {
        0=>{p[11]=80;return 0x66}
        1=>{assert_eq!((p[4],p[9]),(14,0));p[5]=128;p[9]=1}
        2=>{assert_eq!((p[4],p[9]),(0x2200,15));p[5]=0x821400;p[9]=3}
        3=>{assert_eq!((p[4],p[9]),(0x2203,12));p[9]=13}
        4=>{assert_eq!(p[4],0xf0000);p[5]=0x400000;p[9]=3}
        _=>panic!(),
    }
    0
}
fn main(){
    let live=probe_sink(1,4).unwrap();
    assert_eq!(live,dp::Sink{rate:20,lanes:2,enhanced:true,repeaters:Some(2)});
    let cache:dp::Cache=unsafe{std::mem::zeroed()};
    let old=cache.begin();
    cache.publish(4,old,Some(live));
    assert_eq!(cache.load(4),live);
    assert_eq!(live.plan(297_000_000,true,30),Some((0x1402,false)));
    assert_eq!(live.plan(270_000_000,true,30),Some((0x1402,true)));
    assert_eq!(live.plan(297_000_000,true,10),None);
    assert_eq!(live.plan(360_000_001,false,30),None);
    cache.publish(4,cache.begin(),None);
    cache.publish(4,old,Some(live));
    assert_eq!(cache.load(4).plan(594_000_000,true,20),Some((0x1404,false)));
    assert!(dp::probe(|_,_|false,||panic!()).is_none());
    for (raw,lanes) in [(0,0),(3,1),(8,4)] {
        let s=dp::probe(|addr,out|match addr{
            14=>true,
            0=>{out[1]=11;out[2]=raw;true}
            0xf0000=>false,
            _=>panic!(),
        },||None).unwrap();
        assert_eq!((s.rate,s.lanes,s.repeaters),(10,lanes,None));
    }
    let mut calls=Vec::new();
    let mut waits=Vec::new();
    assert!(dp::train(0x1402,false,live.repeaters,|cmd,data|{
        calls.push((cmd,data>>19));
        if calls.len()<=3 {Err(4)} else {Ok(())}
    },|ms|waits.push(ms)));
    assert_eq!(waits,[4,4]);
    assert_eq!(calls,[(0x2187,2),(0x2187,2),(0x2187,2),(0x6187,2),(0x2187,1),(0x2187,0)]);
    let mut commands=Vec::new();
    assert!(!dp::train(0x604,true,None,|cmd,_|{commands.push(cmd);Err(0)},|_|panic!()));
    assert_eq!(commands,[0x83,0x4083]);
}
""", "dp_sink_caps")
