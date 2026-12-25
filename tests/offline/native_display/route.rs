// SPDX-License-Identifier: MIT
const DP: u32 = 1;
const HDMI: u32 = 2;
#[path = "../../../kernel-open/nvidia-modeset/modeset_route.rs"]
mod route;
use route::*;

use std::cell::UnsafeCell;
const CORE_SOR_SET_CTRL_BASE: u32 = 0x300;
const CORE_WIN_SET_CTRL_BASE: u32 = 0x1000;
const HEAD_SET_CTRL_CURSOR: u32 = 0x9c;
const HEAD_SET_DISPLAY_ID0: u32 = 0x20;
const CORE_UPDATE: u32 = 0x200;
const EBUSY: i32 = -16;
struct Display {
    route: Route,
    bar: *mut u32,
    core_put: UnsafeCell<u32>,
    core_pb: bool,
}
struct Commit {
    display: u32,
    head: u32,
    connector_type: u32,
}
#[derive(Default)]
struct HeadState {
    display: u32,
    sor: Option<u32>,
    detach_pending: bool,
}
struct Stream<'a> {
    control: *mut u32,
    buffer: &'a bool,
    put: &'a mut u32,
}
impl Stream<'_> {
    fn reserve(&mut self, _: u32) -> bool {
        *self.buffer
    }
    fn emit(&mut self, methods: &[(u32, u32)]) {
        for &(offset, value) in methods {
            unsafe { self.control.add(offset as usize / 4).write(value) };
            *self.put += 8;
        }
    }
    fn kickoff(&self) {}
}
mod bindings {
    pub unsafe fn msleep(ms: u32) {
        assert_eq!(ms, 40);
    }
}
fn wait_idle(_: *mut u32, _: u32) -> bool {
    true
}
impl Display {
    fn core_read(&self, offset: u32) -> u32 {
        unsafe { self.bar.add(offset as usize / 4).read() }
    }
}

fn main() {
    let mut r = [0u32; 0x4000 / 4];
    for head in 0..4 {
        for sor in 0..4 {
            r.fill(0);
            let id = 1 << (head * 4 + sor);
            r[(0x300 + 0x20 * sor as usize) / 4] = ((8 + (sor & 1)) << 8) | (1 << head);
            let mut boot = Route::capture(0xca7d, id, 4, 4, |off| r[off as usize / 4]);
            assert_eq!((boot.id, boot.head, boot.sor), (id, head, sor));
            let mut display = Display {
                route: boot,
                bar: r.as_mut_ptr(),
                core_put: UnsafeCell::new(0),
                core_pb: false,
            };
            let config = Commit {
                display: id,
                head,
                connector_type: DP,
            };
            let mut state = HeadState::default();
            let hb = 0x2000 + 0x800 * head;
            let win = (0x1000 + head * 0x80) as usize / 4;
            r[win] = head;
            r[(hb + 0x9c) as usize / 4] = 0xa1;
            let before = r;
            assert_eq!(display.detach_firmware(&config, &mut state, hb), Err(EBUSY));
            assert_eq!(r, before);
            display.core_pb = true;
            r[win] = 15;
            assert_eq!(display.detach_firmware(&config, &mut state, hb), Err(EBUSY));
            r[win] = head;
            let saved = display
                .detach_firmware(&config, &mut state, hb)
                .unwrap()
                .unwrap();
            assert_eq!(r[win], 15);
            assert_eq!(r[(0x300 + 0x20 * sor) as usize / 4], 0);
            let addr = 0x300 + 0x20 * sor;
            assert_eq!(detach_sor(&display, head, state.sor), Some((addr, 0)));
            assert_eq!(detach_sor(&display, head, None), None);
            r[addr as usize / 4] = 1 << ((head + 1) % 4);
            assert_eq!(detach_sor(&display, head, state.sor), None);
            r[addr as usize / 4] = 0;
            assert!(state.detach_pending);
            display.restore_firmware(saved);
            assert_eq!(r, before);
            boot.multi = true;
            boot.rgb8 = true;
            let other = 1 << 24;
            let primary = 1 << head;
            let sides = boot.possible(other, id, 15);
            assert_eq!(boot.possible(id, id, 15), primary);
            assert_eq!(boot.possible(other, 0, 15), 15);
            assert_eq!(sides & primary, 0);
            assert_eq!(sides.count_ones(), 2);
            let side = sides.trailing_zeros();
            assert!(boot_topology_valid(
                primary | (1 << side),
                primary,
                sides,
                primary
            ));
            assert!(!boot_topology_valid(1 << side, primary, sides, 0));
            assert!(!boot_topology_valid(primary, primary, sides, 1 << side));
            assert!(!boot_topology_valid(15, primary, sides, primary));
            assert!(boot_topology_valid(0, primary, sides, 0));
            assert!(boot.allows(id, head, true, 4, None));
            assert!(!boot.allows(id, side, true, 4, None));
            assert!(!boot.allows(other, side, true, 4, None));
            assert!(!boot.allows(other, side, true, 4, Some(other)));
            assert!(boot.allows(other, side, false, 4, None));
            for i in 0..4 {
                assert_eq!(
                    boot.allows(other, i, true, 4, Some(id)),
                    sides & (1 << i) != 0
                );
            }
            assert!(boot.rgb8(id, DP));
            assert!(boot.rgb8(other, HDMI));
            assert!(!boot.rgb8(id, 3));
            boot.multi = false;
            assert!(!boot.rgb8(other, HDMI));
            assert_eq!(boot.possible(id, id, 15), 15);
            boot.rgb8 = false;
            assert!(!boot.rgb8(id, DP));
            r[(0x2020 + 0x800 * head as usize) / 4] = 1 << 30;
            assert_eq!(
                Route::capture(0xca7d, id, 4, 4, |off| r[off as usize / 4]).id,
                0
            );
        }
    }
    r.fill(0);
    assert!(can_switch_sst(false, false, 4, |_| 0));
    assert!(!can_switch_sst(true, false, 4, |_| 0));
    assert!(!can_switch_sst(false, true, 4, |_| 0));
    assert!(!can_switch_sst(false, false, 5, |_| 0));
    r[0x300 / 4] = 0x801;
    assert!(!can_switch_sst(false, false, 4, |off| r[off as usize / 4]));
    r[0x320 / 4] = 0x902;
    assert_eq!(
        Route::capture(0xca7d, 4, 4, 4, |off| r[off as usize / 4]).id,
        0
    );
    r[0x320 / 4] = 0;
    assert_eq!(
        Route::capture(0xca7d, 6, 4, 4, |off| r[off as usize / 4]).id,
        0
    );
    assert_eq!(
        Route::capture(0xc97d, 4, 4, 4, |off| r[off as usize / 4]).id,
        0
    );
    assert_eq!(secondary_tile(1, 1, |off| r[off as usize / 4]), Some(2));
    r[0x2060 / 4] = 4;
    assert_eq!(secondary_tile(1, 1, |off| r[off as usize / 4]), Some(3));
    r[0x1014 / 4] = 8;
    assert_eq!(secondary_tile(1, 1, |off| r[off as usize / 4]), None);
}
