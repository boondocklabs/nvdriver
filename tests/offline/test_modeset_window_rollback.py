# SPDX-License-Identifier: MIT
import unittest

from _modeset_source import display_setup
from native_fixture import KERNEL, function, run_rust


class WindowRollback(unittest.TestCase):
    def test_missing_window_aborts_before_publication(self):
        folder = KERNEL / "nvidia-modeset"
        session = (folder / "modeset_display_session_native.rs").read_text()
        backend = (folder / "modeset_backend_native.rs").read_text()
        opening = function(backend, "open_device")
        rollback = opening.index("kms_display_close(")
        self.assertLess(opening.index("kms_vblank_destroy("), rollback)
        self.assertLess(rollback, opening.index("kms_vblank_register_irqs("))
        self.assertLess(rollback, opening.index("OPEN_DEVICES ="))
        self.assertIn("display.setup_channels(display.num_heads, &mut setup)", session)
        setup = function(session, "window_control", "    ") + function(session, "setup_channels", "    ")
        run_rust("""
#![allow(dead_code)]
use std::cell::UnsafeCell;
use std::ffi::c_void;
const CHANNEL_STRIDE:usize = 4096;
const PUT_LIMIT:u32 = 4096;
const CORE_CHANNEL:u32 = 1;
const WIN_CHANNEL_BASE:u32 = 10;
const WIN_PB_CTX_BASE:u32 = 20;
const WIN_PB_MEM_BASE:u32 = 30;
const CURSOR_CHANNEL_BASE:u32 = 40;
const NVDISPLAY:u32 = 2;
const CORE_PB_MEM:u32 = 3;
const CORE_PB_CTX:u32 = 4;
const NOTIFIER_MEMORY:u32 = 5;
const NOTIFIER_CONTEXT:u32 = 6;
const CHANNEL_DMA_BYTES:u64 = 4096;
#[derive(Default)]
struct Dma { dma_addr:u64 }
#[derive(Default)]
struct DmaChannelParams { channel_instance:u32, object_buffer:u32, control:u64, pad:u32 }
type CursorChannelParams = DmaChannelParams;
#[derive(Default)]
struct Caps { display_present:u32, core_channel_class:u32, window_channel_class:u32, cursor_channel_class:u32 }
#[derive(Default)]
struct Display {
    gpu_id:u32, h_client:u32, caps:Caps, core_pb:Dma, core_notifier:Dma, win_pb:[Dma;4],
    cursor_ready:[bool;4], win_ready:[bool;4], hw_channels_ready:bool, core_ready:bool, notify_bound:bool,
    bar:*mut c_void, win_put:UnsafeCell<[u32;4]>, crc_notifiers:[Dma;4], fail:u32,
}
mod kernel {
    macro_rules! pr_warn { ($($arg:tt)*) => {{}} }
    macro_rules! pr_info { ($($arg:tt)*) => {{let _=format!($($arg)*);}} }
    pub(crate) use {pr_warn,pr_info};
}
""" + display_setup(session) + """
fn alloc_dma_context(_:u32,_:u32,_:u32,_:u32,_:u32,_:u64,_:&mut Dma,_:&mut Setup,_:&str,_:&str)->bool { true }
unsafe fn nv_rs_modeset_gsp_bind_ctxdma(_:u32,_:u32,_:u32,_:u32)->u32 { 0 }
mod pushbuffer {
    use super::c_void;
    pub fn read_get(_:*mut c_void)->u32 { 0 }
    pub unsafe fn nvdisp_pb_kickoff(_:*mut c_void,_:u32) {}
}
impl Dma { fn allocate(&mut self,_:u32,_:u32,_:u32,_:&mut Setup) {} }
impl Display {
    fn allocate_display_channel(&self,handle:u32,_:u32,_:&mut DmaChannelParams)->u32 {
        u32::from(handle == self.fail)
    }
    fn initialise_c57d_core(&self,_:u32)->bool { true }
    fn alloc(&self,_:u32,_:u32,_:u32,_:&mut CursorChannelParams)->u32 { 0 }
""" + setup + """
}
fn main() {
    for missing in 0..=4 {
        let mut d = Display { fail:WIN_CHANNEL_BASE + missing, ..Display::default() };
        d.caps = Caps { display_present:1, core_channel_class:0xc57d,
                        window_channel_class:1, cursor_channel_class:1 };
        let mut result=Setup::default();
        assert_eq!(d.setup_channels(4, &mut result).is_ok(), missing == 4);
        assert_eq!(result.first,(missing!=4).then_some(("window channel alloc",1,0)));
        assert!(d.core_ready);
        assert_eq!(d.hw_channels_ready, missing == 4);
        assert_eq!(d.win_ready, std::array::from_fn(|i| i < missing as usize));
    }
    let mut soft = Display::default();
    assert!(soft.setup_channels(4, &mut Setup::default()).is_ok());
    assert!(!soft.core_ready && !soft.hw_channels_ready);
}
""")
