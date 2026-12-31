"""Exercise the actual Rust ownership, PCI exclusion and reset decision paths."""
import unittest
from native_fixture import KERNEL, function, run_rust_case

SRC = (KERNEL / "nvidia/retained_native.rs").read_text()


class Retained(unittest.TestCase):
    def test_release(self):
        registry = SRC[SRC.index("#[derive(Clone, Copy, Default, PartialEq, Eq)]"):SRC.index("kernel::sync::global_lock!")]
        methods = SRC[SRC.index("impl Registry {"):SRC.index("pub(crate) fn blocked")]
        code = r"""
#![allow(non_camel_case_types,dead_code,unsafe_op_in_unsafe_fn,unused_unsafe)]
use core::{mem::MaybeUninit,ptr};
use std::sync::{Mutex,MutexGuard};
struct Owner;
struct Lock(Mutex<Registry>);
impl Lock {
    fn lock(&self)->MutexGuard<'_,Registry> {self.0.lock().unwrap()}
}
static SETS:Lock=Lock(Mutex::new(Registry{head:ptr::null_mut(),recovered:[ptr::null_mut();160]}));
static mut DISPOSED:usize=0;
unsafe fn dispose(mut link:*mut Link) {
    while !link.is_null() { DISPOSED+=1;link=(*link).next; }
}
mod b {
    pub const EIO:u32=5;pub const EBUSY:u32=16;pub const EOPNOTSUPP:u32=95;
    pub const ENOENT:u32=2;pub const ENODEV:u32=19;pub const ENOSPC:u32=28;
    pub const ENOMEM:u32=12;pub const RPM_GET_PUT:u32=4;
    pub const PCI_PM_CTRL:u32=4;pub const PCI_PM_CTRL_STATE_MASK:u32=3;
    pub const PCI_PM_CTRL_NO_SOFT_RESET:u32=8;
    #[derive(Default)] pub struct Usage {pub counter:i32}
    #[derive(Default)] pub struct Power {pub usage_count:Usage}
    #[derive(Default)] pub struct device {pub driver:*mut u8,pub power:Power,pub resume:i32,pub dma_range_map:usize}
    #[derive(Default)] pub struct Resource {pub start:u64,pub end:u64}
    #[derive(Default)] pub struct pci_dev {
        pub dev:device,pub driver:*mut u8,pub resource:[Resource;1],pub pm_cap:u8,
        pub vf:u32,pub vfs:i32,pub busy:bool,pub locked:bool,pub pmcsr:u16,pub probe:i32,
        pub reset:i32,pub attempts:u32,pub enabled:bool,
    }
    impl pci_dev {pub fn is_virtfn(&self)->u32{self.vf}}
    pub unsafe fn get_device(d:*mut device)->*mut device {d}
    pub unsafe fn __pm_runtime_resume(d:*mut device,_:i32)->i32 {
        (*d).power.usage_count.counter+=1;(*d).resume
    }
    pub unsafe fn pci_dev_trylock(p:*mut pci_dev)->i32 {(*p).locked=!(*p).busy; (*p).locked as i32}
    pub unsafe fn pci_dev_unlock(p:*mut pci_dev) {assert!((*p).locked);(*p).locked=false}
    pub unsafe fn pci_num_vf(p:*mut pci_dev)->i32{(*p).vfs}
    pub unsafe fn pcie_reset_flr(p:*mut pci_dev,probe:bool)->i32{assert!(probe);(*p).probe}
    pub unsafe fn pci_read_config_word(p:*mut pci_dev,_:i32,v:&mut u16)->i32{*v=(*p).pmcsr;0}
    pub fn pci_set_power_state(_:*mut pci_dev,_:i32)->i32{0}
    pub fn pci_clear_master(_:*mut pci_dev){}
    pub unsafe fn pci_enable_device_mem(p:*mut pci_dev)->i32{(*p).enabled=true;0}
    pub unsafe fn pci_disable_device(p:*mut pci_dev){(*p).enabled=false}
    pub fn pci_iomap(p:*mut pci_dev,_:i32,_:u64)->*mut u8{p.cast()}
    pub fn pci_iounmap(_:*mut pci_dev,_:*mut u8){}
}
unsafe fn reset_mapped(p:*mut b::pci_dev,_:*mut u8,_:u64)->Status {
    assert!((*p).locked && (*p).enabled);(*p).attempts+=1;check((*p).reset)
}
""" + registry + methods + function(SRC, "parse_bdf") + SRC[
            SRC.index("const IO:"):SRC.index("unsafe fn reset_mapped")
        ] + "unsafe " + function(SRC, "reset_unbound") + "unsafe " + function(SRC, "recover") + r"""
fn main() {
    assert_eq!(parse_bdf(b"1234:aB:1f.7\n"),Some((0x1234,0xab,255)));
    for s in ["0000:00:20.0","0000:00:01.8","0000:00:01.0x","000:00:01.0","0000:+1:01.0"] {
        assert!(parse_bdf(s.as_bytes()).is_none());
    }
    let mut p=b::pci_dev::default();
    p.resource[0].end=(2<<20)-1;
    let mut other=b::device::default();
    let mut a=Link::new(); let mut b=Link::new(); let mut c=Link::new();
    unsafe {
        let run=|gpu:&mut b::pci_dev| {
            let result=recover(gpu);
            assert_eq!(gpu.dev.power.usage_count.counter,0);
            assert!(!gpu.locked && !gpu.enabled);
            result
        };
        assert_eq!(run(&mut p),Err(ABSENT));
        a.device=&raw mut p.dev;b.device=&raw mut other;c.device=a.device;
        b.next=&raw mut c;a.next=&raw mut b;SETS.lock().head=&raw mut a;
        p.dev.dma_range_map=1;assert_eq!(run(&mut p),Err(BUSY));p.dev.dma_range_map=0;
        p.dev.resume=-22;assert_eq!(run(&mut p),Err(-22));p.dev.resume=0;
        p.busy=true;assert_eq!(run(&mut p),Err(BUSY));p.busy=false;
        p.driver=ptr::dangling_mut();assert_eq!(run(&mut p),Err(BUSY));p.driver=ptr::null_mut();
        p.vfs=1;assert_eq!(run(&mut p),Err(BUSY));p.vfs=0;
        p.vf=1;assert_eq!(run(&mut p),Err(BUSY));p.vf=0;
        p.probe=1;assert_eq!(run(&mut p),Err(UNSUPPORTED));p.probe=0;
        p.pm_cap=1;p.pmcsr=3;assert_eq!(run(&mut p),Err(UNSUPPORTED));p.pmcsr=0;
        assert_eq!(p.attempts,0);
        for rc in [-110,-5,-95] {
            p.reset=rc;assert_eq!(run(&mut p),Err(rc));assert!(DISPOSED==0);
        }
        p.reset=0;assert_eq!(run(&mut p),Ok(()));assert!(DISPOSED==2);
        assert!(SETS.lock().has(&raw mut other));
        assert_eq!(run(&mut p),Err(ABSENT));assert!(DISPOSED==2);
        assert_eq!(p.attempts,4);
        // A late worker can retire another set for a recovered GPU.
        c.next=SETS.lock().head;
        SETS.lock().head=&raw mut c;
        assert_eq!(run(&mut p),Ok(()));
        assert!(DISPOSED==3);
        assert_eq!(SETS.lock().recovered.iter().filter(|d| !d.is_null()).count(),1);
    }
}
"""
        run_rust_case(code, "release_retained", cfg=("CONFIG_PM", "CONFIG_PCI_IOV"))
