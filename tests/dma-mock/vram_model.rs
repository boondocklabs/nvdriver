// SPDX-License-Identifier: MIT

//! Register window and device-memory model for guarded VRAM tests.

const SIZE: usize = 8 * 1024 * 1024;
const IO: i32 = -5;
const INVALID: i32 = -22;

#[derive(Default)]
pub(super) struct Vram {
    pub(super) enabled: bool,
    scrub: bool,
    pub(super) window: u32,
    wpr_selector: u32,
    vpr_selector: u32,
    calls: u32,
    fail_at: u32,
    bytes: Vec<u8>,
}

impl Vram {
    pub(super) fn enable(&mut self, scrub: bool) {
        self.enabled = true;
        self.scrub = scrub;
        self.window = 0xa0000070;
        self.wpr_selector = 5;
        self.vpr_selector = 7;
        self.calls = 0;
        self.fail_at = 0;
        if self.bytes.is_empty() {
            self.bytes.resize(SIZE, 0xab);
        } else {
            self.bytes.fill(0xab);
        }
    }

    pub(super) fn fail_after(&mut self, calls: u32) {
        self.fail_at = if calls == 0 {
            0
        } else {
            self.calls.wrapping_add(calls)
        };
    }

    pub(super) fn word(&self, physical: u64) -> u32 {
        // The test can inspect an untouched (zeroed) memory model before enabling it.
        assert!(physical <= SIZE as u64 - 4);
        if self.bytes.is_empty() {
            return 0;
        }
        let index = physical as usize;
        u32::from_ne_bytes(self.bytes[index..index + 4].try_into().unwrap())
    }

    fn window_offset(&self, offset: u64) -> Result<usize, i32> {
        let physical = (u64::from(self.window & 0xffffff) << 16) + offset - 0x700000;
        if physical > SIZE as u64 - 4 {
            return Err(INVALID);
        }
        Ok(physical as usize)
    }

    pub(super) fn read(&mut self, offset: u64) -> Result<u32, i32> {
        self.calls = self.calls.wrapping_add(1);
        if self.calls == self.fail_at {
            return Err(IO);
        }
        match offset {
            0x100ce0 => Ok(0x80), // 8 MiB
            0x12006c => Ok(2),
            0x1700 => Ok(self.window),
            0x100cd0 => Ok(self.vpr_selector | if self.scrub { 16 } else { 0 }),
            0x100cd4 => {
                let value = match self.wpr_selector {
                    2 => 0x1000,
                    3 => 0x1200,
                    4 => 0x3000,
                    _ => 0,
                };
                Ok(value | self.wpr_selector)
            }
            0x700000..0x800000 => Ok(self.word(self.window_offset(offset)? as u64)),
            _ => Err(INVALID),
        }
    }

    pub(super) fn write(&mut self, offset: u64, value: u32) -> Result<(), i32> {
        self.calls = self.calls.wrapping_add(1);
        match offset {
            0x1700 => self.window = value,
            0x100cd0 => self.vpr_selector = value & 15,
            0x100cd4 => self.wpr_selector = value & 15,
            0x700000..0x800000 => {
                let index = self.window_offset(offset)?;
                self.bytes[index..index + 4].copy_from_slice(&value.to_ne_bytes());
            }
            _ => return Err(INVALID),
        };
        // Some failed writes have already reached the device.
        if self.calls == self.fail_at {
            Err(IO)
        } else {
            Ok(())
        }
    }
}
