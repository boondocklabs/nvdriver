"""Exercise the unified Rust DMA retention registry and bus notification cleanup."""
import unittest
from native_fixture import KERNEL, function, run_rust_case

SRC = (KERNEL / "nvidia/retained_native.rs").read_text()


class PciDmaRetention(unittest.TestCase):
    def test_disconnect_requires_original_dma_config(self):
        registry = SRC[SRC.index("#[derive(Clone, Copy, Default, PartialEq, Eq)]"):SRC.index("kernel::sync::global_lock!")]
        methods = SRC[SRC.index("impl Registry {"):SRC.index("/// # Safety")]
        run_rust_case(r"""
#![allow(dead_code,non_camel_case_types,unused_unsafe,unsafe_op_in_unsafe_fn)]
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
    assert!(SETS.0.try_lock().is_ok());
    while !link.is_null() { DISPOSED+=1;link=(*link).next; }
}
mod pci {
    pub fn disconnected(p:*mut super::b::pci_dev)->bool { unsafe { (*p).disconnected } }
}
mod b {
    #[derive(Default)] pub struct device {
        pub dma_ops:usize,pub domain:usize,pub dma_range_map:usize
    }
    pub unsafe fn iommu_get_domain_for_dev(dev:*mut device)->usize { (*dev).domain }
    #[derive(Default)] pub struct pci_dev {
        pub dev:device,pub disconnected:bool
    }
}
""" + registry + methods + "unsafe " + function(SRC,"reap_disconnected") + r"""
fn main() {
    let mut p=b::pci_dev::default();
    let mut other=b::pci_dev::default();
    let mut a=Link::new(); let mut b=Link::new(); let mut c=Link::new();
    unsafe {
        a.device=&raw mut p.dev;b.device=&raw mut other.dev;c.device=a.device;
        let last=&raw mut c;
        b.next=last;a.next=&raw mut b;SETS.lock().head=&raw mut a;
        assert_eq!(pending_count(),3);
        reap_disconnected(&mut p);
        assert!(DISPOSED==0);
        p.disconnected=true;
        for (ops,domain,ranges) in [(1,0,0),(0,1,0),(0,0,1)] {
            p.dev.dma_ops=ops;p.dev.domain=domain;p.dev.dma_range_map=ranges;
            reap_disconnected(&mut p);
            assert!(DISPOSED==0);
        }
        p.dev.dma_range_map=0;
        (*last).config.ops=1;
        reap_disconnected(&mut p);
        assert!(DISPOSED==0);
        (*last).config.ops=0;
        reap_disconnected(&mut p);
        assert!(DISPOSED==2);
        assert_eq!(pending_count(),1);
        assert!(blocked(&raw mut other.dev));
        assert!(!blocked(&raw mut p.dev));
        reap_disconnected(&mut p);
        assert!(DISPOSED==2);
        other.disconnected=true;
        reap_disconnected(&mut other);
        assert_eq!(pending_count(),0);
        assert!(DISPOSED==3);
    }
}
""", "pci_dma_retention", cfg=("CONFIG_DMA_OPS", "CONFIG_IOMMU_API"))
