# SPDX-License-Identifier: MIT
"""Exercise coherent GSP queues, PCI identity, and PROM/expansion ROM reads in Rust."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class GspDmaVbiosAndQueueHostTests(unittest.TestCase):
    def setUp(self):
        self.gpu = KERNEL.parent / "src/nvidia/src/gpu"
        self.boot = (KERNEL.parent / "src/nvidia/kernel/gsp_bringup/ga102_boot.rs").read_text()
        self.adapter = (KERNEL / "nvidia/gsp_native.rs").read_text()

    def test_queue_lifecycle(self):
        constants = (self.gpu / "gsp_msgq.rs").read_text()
        body = constants[constants.index("pub const GSP_CMDQ_BYTES:"):constants.index("/// Total 4 KiB pages")]
        boot = self.boot
        body += boot[boot.index("const QUEUE_PAGE:"):boot.index("struct HeapBuf {")]
        body += boot[boot.index("pub(crate) struct DmaBuffer {"):boot.index("    fn write_all(&self, dma:")]
        body += function(boot[boot.index("impl DmaBuffer {"):], "release", "    ") + "\n}"
        run_rust_case(r"""
extern crate self as kernel;
use std::{ptr,sync::atomic::{AtomicU32,Ordering}};
mod bindings {
    use super::*;
    pub const PAGE_SIZE:usize=4096;
    pub static WRITES:AtomicU32=AtomicU32::new(0);
    pub static READS:AtomicU32=AtomicU32::new(0);
    pub unsafe fn dma_wmb(){ WRITES.fetch_add(1,Ordering::Relaxed); }
    pub unsafe fn dma_rmb(){ READS.fetch_add(1,Ordering::Relaxed); }
}
const MSG_PAGE_BYTES:usize=4096;
enum GspAbiVersion {R580,R620}
struct Backing { coherent:bool }
struct DeviceMapping { address:u64, bytes:u64 }
struct Error(i32);
#[derive(Default)]
struct LinuxDma {
    fail:&'static str,
    data:Vec<u8>,
    mapped:bool,
}
impl LinuxDma {
    fn allocate(&mut self,bytes:u64,align:u64)->Result<Backing,Error>{
        assert_eq!(align,4096);
        assert!(self.data.is_empty());
        if self.fail=="alloc" {return Err(Error(-12))}
        if self.fail=="gone" {return Err(Error(-19))}
        self.data.resize(bytes as usize,0);
        Ok(Backing{coherent:self.fail!="streaming"})
    }
    fn map(&mut self,_:&Backing)->Result<DeviceMapping,Error>{
        if self.fail=="map" {return Err(Error(-5))}
        assert!(!self.mapped);
        self.mapped=true;
        Ok(DeviceMapping {address:0x1_0030_0000 + u64::from(self.fail=="unaligned"),
            bytes:self.data.len() as u64 - u64::from(self.fail=="short")})
    }
    unsafe fn shared_cpu_ptr(&mut self,_:&Backing,_:&DeviceMapping)->Result<(*mut u8,usize),Error>{
        if self.fail=="cpu" {return Err(Error(-5))}
        let data=if self.fail=="null" {ptr::null_mut()} else {self.data.as_mut_ptr()};
        Ok((data,self.data.len()-usize::from(self.fail=="small")))
    }
    fn unmap(&mut self,_:&Backing,_:&DeviceMapping){assert!(self.mapped); self.mapped=false;}
    fn release(&mut self,_:&Backing){
        assert!(!self.mapped && !self.data.is_empty()); self.data.clear();
    }
}
""" + body + r"""
fn main() {
    use GspAbiVersion::*;
    for bytes in [0,4096*4,4096*5+1,4096*513] {
        assert_eq!(queue_table(&mut vec![0;bytes],0),Err(-22));
    }
    assert_eq!(queue_table(&mut vec![0;4096*5],u64::MAX-4095),Err(-22));
    assert_eq!(queue_table(&mut vec![0;4096*512],0),Ok(512));
    for (fail,err) in [("gone",-19),("alloc",-12),("map",-5),("streaming",-22),
            ("unaligned",-22),("short",-22),("cpu",-5),("null",-12),("small",-12)] {
        let mut dma=LinuxDma{fail,..LinuxDma::default()};
        assert_eq!(SharedQueueOwned::allocate(&mut dma,R620).err(),Some(err));
        assert!(!dma.mapped && dma.data.is_empty());
    }
    assert_eq!(bindings::WRITES.load(Ordering::Relaxed),0);
    for (abi,pages) in [(R580,129),(R620,193)] {
        let mut dma=LinuxDma::default();
        let mut q=SharedQueueOwned::allocate(&mut dma,abi).unwrap();
        assert_eq!(q.pt_entries,pages);
        let base=q.pt_dma;
        assert_eq!(base,0x1_0030_0000);
        let bytes=q.as_mut_slice();
        assert_eq!(bytes.len(),pages as usize*4096);
        for i in 0..pages as usize {
            assert_eq!(u64::from_le_bytes(bytes[i*8..i*8+8].try_into().unwrap()),base+i as u64*4096);
        }
        assert!(bytes[pages as usize*8..].iter().all(|&v|v==0));
        observe_queue();
        q.release(&mut dma);
        q.release(&mut dma);
        assert!(q.as_mut_slice().is_empty() && !dma.mapped && dma.data.is_empty());
    }
    assert_eq!(bindings::WRITES.load(Ordering::Relaxed),2);
    assert_eq!(bindings::READS.load(Ordering::Relaxed),2);
}
""", "gsp_queue", cfg=("nv_rs_unified",))

    def test_pci_info(self):
        boot = self.boot
        native = self.adapter
        info = native[native.index("/// Linux PCI facts"):native.index("#[cfg(CONFIG_X86)]", native.index("/// Linux PCI facts"))]
        body = boot[boot.index("pub(crate) struct GspPciInfo {"):].split("\n}",1)[0] + "\n}"
        body += function(boot,"pci_info")
        run_rust_case(r"""
#![allow(dead_code)]
use std::ffi::c_void;
mod gsp_native {
    use super::*;
""" + info + r"""
    pub unsafe fn read_pci_info(pci:*mut c_void,out:&mut PciInfo)->Result<(),i32>{
        // SAFETY: the fixture passes a borrowed PCI snapshot or a null device.
        let input=unsafe {pci.cast::<PciInfo>().as_ref()}.ok_or(-19)?;
        out.bar=input.bar; out.dev_id=input.dev_id; out.primary_vga=input.primary_vga;
        out.vendor=0x10de; out.device=0x2684; out.subsystem_vendor=0x10de; out.subsystem_device=0x1685;
        out.max_user_va=1<<47; out.page_size=4096; out.domain=3; out.revision=0xa1;
        Ok(())
    }
}
""" + body + r"""
fn main() {
    let mut dev=gsp_native::PciInfo::default();
    assert_eq!(pci_info(std::ptr::null_mut()).err(),Some(-19));
    dev.bar[0]=0xf6000000; dev.bar[1]=0xe000000000; dev.bar[3]=0xf4000000;
    dev.dev_id=(0xb3<<8)|(0x0c<<3)|2;
    for flag in [1,0] {
        dev.primary_vga=flag;
        let p=pci_info((&raw mut dev).cast()).unwrap();
        assert_eq!((p.bar0_phys,p.bar1_phys,p.bar2_phys),(0xf6000000,0xe000000000,0xf4000000));
        assert_eq!((p.domain,p.bus,p.device,p.function),(3,0xb3,0x0c,2));
        assert_eq!((p.vendor_id,p.device_id,p.subvendor_id,p.subdevice_id),(0x10de,0x2684,0x10de,0x1685));
        assert_eq!((p.revision_id,p.is_primary,p.host_page_size,p.max_user_va),(0xa1,flag,4096,1<<47));
    }
}
""", "gsp_pci_info", cfg=("nv_rs_unified",))

    def test_prom_and_expansion_rom(self):
        rom = (self.gpu / "ga10x_gsp.rs").read_text()
        code = rom[rom.index("const ROM_SIG:"):rom.index("/// Walks the PCI images, finds the BIT table")]
        copy = "pub unsafe " + function(self.adapter, "copy_expansion_rom")
        functions = function(self.boot,"read_prom") + function(self.boot,"read_vbios")
        run_rust_case(r"""
#![allow(dead_code)]
extern crate self as nv_rs_core;
use std::{ffi::c_void,ptr};
mod gpu { pub mod ga10x_gsp {
    #[derive(Debug)]
    pub enum Error {Truncated,Unsupported}
    type Result<T> = std::result::Result<T, Error>;
""" + code + r"""
}}
const VBIOS_MAX_BYTES:usize=0x100000;
trait RegisterIo {fn read32(&mut self,off:u32)->Result<u32,()>;}
impl RegisterIo for Vec<u8> {
    fn read32(&mut self,off:u32)->Result<u32,()> {
        let idx=(off-0x300000) as usize;
        assert_eq!(idx%4,0);
        Ok(u32::from_le_bytes(self[idx..idx+4].try_into().unwrap()))
    }
}
#[derive(Default)]
struct Device {rom:Vec<u8>,maps:u32,unmaps:u32,removed:bool}
mod gsp_native {
    use super::*;
    unsafe fn pdev(pci:*mut c_void)->*mut Device {pci.cast()}
    unsafe fn nv_rs_pci_is_removed(pci:*mut c_void)->bool {
        // SAFETY: the fixture holds the non-null device.
        unsafe {(*pdev(pci)).removed}
    }
    mod bindings {
        use super::*;
        pub unsafe fn pci_map_rom(p:*mut Device,size:&mut usize)->*mut u8 {
            // SAFETY: exclusive device borrow for each map call.
            let d=unsafe {&mut *p};
            if d.rom.is_empty(){return ptr::null_mut()}
            d.maps+=1;
            *size=d.rom.len();
            d.rom.as_mut_ptr()
        }
        pub unsafe fn pci_unmap_rom(p:*mut Device,src:*mut u8) {
            // SAFETY: the mapped ROM is live until this call.
            let d=unsafe {&mut *p};
            assert_eq!(d.rom.as_mut_ptr(),src);
            d.unmaps+=1;
        }
        pub unsafe fn memcpy_fromio(dst:*mut u8,src:*mut u8,len:usize) {
            // SAFETY: the driver clips to both non-overlapping buffers.
            unsafe {ptr::copy_nonoverlapping(src,dst,len)};
        }
    }
""" + copy + "\n}" + functions + r"""
fn word(p:&mut [u8],i:usize,n:u32){p[i..i+4].copy_from_slice(&n.to_le_bytes());}
fn image(p:&mut [u8],sig:u16,rel:usize,kind:&[u8;4],blocks:u8,last:u8) {
    p[..2].copy_from_slice(&sig.to_le_bytes());
    p[0x18]=rel as u8;
    p[rel..rel+4].copy_from_slice(kind);
    p[rel+10]=0x18; p[rel+16]=blocks; p[rel+21]=last;
}
fn main() {
    let mut dev=Device::default();
    let pci=(&raw mut dev).cast();
    let mut src=vec![0u8;0x8000];
    let mut dst=vec![0xa5;src.len()];
    image(&mut src,0xaa55,0x23,b"PCIR",1,0);
    image(&mut src[512..],0xaa55,0x40,b"NPDS",2,0x80);
    word(&mut src,1532,0xaabbccdd);
    assert_eq!(read_vbios(pci,&mut src,&mut dst),Ok(1536));
    assert_eq!(dst[..1536],src[..1536]);
    for (ver,start,sig,kind,blocks) in [(1,0x400,0x4e56,b"RGIS",1),
                                        (2,0x400,0x4e56,b"RGIS",1),
                                        (3,0x3000,0xbb77,b"PCIR",2)] {
        src.fill(0);
        src[..4].copy_from_slice(b"NVGI");
        word(&mut src,4,(ver<<8)|(0x100<<16));
        if ver==3 {
            word(&mut src,8,0x200);
            word(&mut src,0x200,0x1000);
            src[0x2000..0x2004].copy_from_slice(b"RFRD");
            word(&mut src,0x2008,start as u32);
        } else {word(&mut src,0x104,start as u32);}
        image(&mut src[start..],sig,0x40,b"PCIR",3,0x80);
        let npde=start+0x60;
        src[npde..npde+4].copy_from_slice(b"NPDE");
        word(&mut src,npde+4,if ver==3 {0x000a0101}else{0x00100100});
        src[npde+8]=1;
        if ver==3 {src[npde+10]=0x80;} // short NPDE has no indicator
        image(&mut src[start+512..],0xaa55,0x40,kind,blocks,0x80);
        let len=(1+blocks as usize)*512;
        word(&mut src,start+len-4,0xcafebabe);
        assert_eq!(read_vbios(pci,&mut src,&mut dst),Ok(len));
        assert_eq!(dst[..len],src[start..start+len]);
    }
    // A broken directory must not select the later AA55 image or read a
    // word outside the PROM. The mock's indexing checks each MMIO address.
    word(&mut src,0x200,0xffff_ffff);
    assert_eq!(read_vbios(pci,&mut src,&mut dst),Err(-2));
    word(&mut src,4,(2<<8)|(0x100<<16));
    word(&mut src,0x104,0x3001);
    assert_eq!(read_vbios(pci,&mut src,&mut dst),Err(-2));
    src.fill(0xff);
    assert_eq!(read_vbios(pci,&mut src,&mut dst[..511]),Err(-22));
    assert_eq!(read_vbios(pci,&mut src,&mut dst),Err(-2));
    dev.rom.resize(511,0);
    assert_eq!(read_vbios(pci,&mut src,&mut dst),Err(-2));
    dev.rom.resize(2048,0x33);
    assert_eq!(read_vbios(pci,&mut src,&mut dst[..1024]),Ok(1024));
    assert_eq!(dst[..1024],dev.rom[..1024]);
    assert_eq!((dev.maps,dev.unmaps),(2,2));
    dev.removed=true;
    assert_eq!(read_vbios(pci,&mut src,&mut dst),Err(-19));
    assert_eq!((dev.maps,dev.unmaps),(2,2));
}
""", "gsp_vbios", cfg=("nv_rs_unified",))
