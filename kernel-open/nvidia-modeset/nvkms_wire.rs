// SPDX-License-Identifier: MIT
//! Per-open NVKMS command translation and reply layouts. Zero is the initial file state.

use super::EINVAL;

#[path = "../../src/nvidia/src/nvkms/protocol.rs"]
pub(super) mod protocol;
pub use protocol::ClientRelease as Abi;

impl Abi {
    pub fn from_version(first: u32) -> Self {
        match &first.to_ne_bytes() {
            b"615." => Self::R615,
            b"620." | b"621." => Self::R620,
            _ => Self::R580,
        }
    }

    pub fn since_615(self) -> bool {
        self != Self::R580
    }

    pub fn display(self, handle: u32) -> u32 {
        if self == Self::R620 {
            1
        } else {
            handle
        }
    }

    pub fn translate(self, command: u32) -> Result<u32, i32> {
        if self.since_615() {
            protocol::cmd_from_615(command)
        } else {
            Ok(command)
        }
    }

    pub fn mode_request(self) -> usize {
        match self {
            Self::R580 => 0xd0,
            Self::R615 | Self::R620 => 0xe0,
        }
    }

    pub fn dynamic_layout(self) -> (usize, usize, usize) {
        match self {
            Self::R580 => (0x8910, 0xce, 0xd1),
            Self::R615 | Self::R620 => (0x8918, 0xd6, 0xda),
        }
    }

    pub fn device_header(self, handle: u32, heads: u32) -> [u32; 13] {
        let mut header = [0; 13];
        header[1] = handle;
        // R620 removed subDeviceMask.
        let first = if self != Self::R620 {
            header[2] = 1;
            3
        } else {
            2
        };
        header[first] = heads;
        header[first + 1] = u32::from(heads != 0);
        header[first + 2] = header[first + 1];
        header
    }
}

#[derive(Default)]
pub struct FileAbi {
    abi: Abi,
    committed: bool,
    pending: u32,
}

impl FileAbi {
    pub fn current(&self) -> Abi {
        self.abi
    }

    /// Before ALLOC_DEVICE, distinguish the event commands by their parameter sizes.
    pub fn for_request(&self, cmd: u32, size: u32) -> Abi {
        if cmd != 0
            && !self.committed
            && self.pending == 0
            && protocol::cmd_size_since_615(cmd, size)
        {
            Abi::R615
        } else {
            self.current()
        }
    }

    // Called under the file lock after a slot has been found. Only the copy
    // to userspace runs outside the lock, and no competing version may race it.
    pub fn begin(&mut self, abi: Abi) -> Result<(), i32> {
        if (self.committed || self.pending != 0) && self.current() != abi {
            return Err(EINVAL);
        }
        self.pending = self.pending.checked_add(1).ok_or(EINVAL)?;
        self.abi = abi;
        Ok(())
    }

    pub fn finish(&mut self, success: bool) {
        self.committed |= success;
        self.pending -= 1;
        if self.pending == 0 && !self.committed {
            self.abi = Abi::R580;
        }
    }
}

// One slot remains empty to distinguish a full ring from an empty one.
const CAPACITY: usize = 16;
#[derive(Default)]
pub struct Events {
    pub mask: u32,
    queue: [(u32, u32); CAPACITY],
    head: usize,
    tail: usize,
}

impl Events {
    pub fn pending(&self) -> bool {
        self.head != self.tail
    }

    pub fn push(&mut self, handle: u32, mask: u32) {
        let next = (self.tail + 1) % CAPACITY;
        if next != self.head {
            self.queue[self.tail] = (handle, mask);
            self.tail = next;
        }
    }

    pub fn pop(&mut self, abi: Abi) -> [u32; 10] {
        let mut reply = [0; 10];
        if self.pending() {
            // Each reply names one display. Keep the remaining bits in the
            // same slot, so a full queue cannot drop part of a multi-DPY event.
            let (handle, pending) = self.queue[self.head];
            let mask = pending & pending.wrapping_neg();
            self.queue[self.head].1 ^= mask;
            if self.queue[self.head].1 == 0 {
                // A zero mask is a single unplug notification.
                self.head = (self.head + 1) % CAPACITY;
            }
            reply[0] = 1;
            reply[4] = handle;
            if abi == Abi::R620 {
                reply[5] = mask;
            } else {
                reply[5] = 1;
                reply[6] = mask;
            }
        }
        reply
    }
}

// A handle is not visible until ALLOC_DEVICE has returned its reply.
// Keep the order of early changes, including an unplug's zero mask.
#[derive(Default)]
pub struct Hotplug {
    returned: bool,
    count: usize,
    early: [u32; CAPACITY - 1],
}

impl Hotplug {
    pub fn changed(&mut self, events: &mut Events, handle: u32, mask: u32) {
        if events.mask & 1 == 0 {
            return;
        }
        if self.returned {
            events.push(handle, mask);
        } else if let Some(slot) = self.early.get_mut(self.count) {
            *slot = mask;
            self.count += 1;
        }
    }

    pub fn publish(&mut self, events: &mut Events, handle: u32) {
        self.returned = true;
        for mask in self.early.iter().take(self.count) {
            events.push(handle, *mask);
        }
        self.count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_layout_across_releases() {
        for (prefix, abi) in [
            (*b"580.", Abi::R580),
            (*b"615.", Abi::R615),
            (*b"620.", Abi::R620),
            (*b"621.", Abi::R620),
        ] {
            let mut f = FileAbi::default();
            assert_eq!(Abi::from_version(u32::from_ne_bytes(prefix)), abi);
            let since = abi.since_615();
            let interest = 33 - u32::from(since);
            let next = interest - 1;
            assert_eq!(f.for_request(interest, 8).translate(interest), Ok(33));
            assert_eq!(f.for_request(next, 48).translate(next), Ok(32));
            assert_eq!(f.current(), Abi::R580);
            assert_eq!(protocol::validate_event_interest_mask(1, 8, since, 64).is_ok(), since);
            f.begin(abi).unwrap();
            f.finish(true);
            assert_eq!(f.for_request(32, 8).translate(32), Ok(if since { 33 } else { 32 }));
            let mut events = Events::default();
            events.push(4, 128);
            let mut reply = [1, 0, 0, 0, 4, 1, 128, 0, 0, 0];
            if abi == Abi::R620 {
                reply[5] = 128;
                reply[6] = 0;
            }
            assert_eq!(events.pop(abi), reply);
            assert_eq!(events.pop(abi), [0; 10]);
        }
    }

    #[test]
    fn multi_display_hotplug_drains_before_advancing_the_ring() {
        for abi in [Abi::R580, Abi::R615, Abi::R620] {
            let mut events = Events::default();
            for handle in 1..CAPACITY as u32 {
                events.push(handle, 0x8000_0005);
            }
            for handle in 1..CAPACITY as u32 {
                for bit in [1, 4, 1 << 31] {
                    assert!(events.pending());
                    let reply = events.pop(abi);
                    assert_eq!(reply[4], handle);
                    assert_eq!(reply[if abi == Abi::R620 { 5 } else { 6 }], bit);
                    // Only after the last bit is the ring ready for another slot.
                    events.push(handle + 100, 0);
                }
            }
            for handle in 1..CAPACITY as u32 {
                let reply = events.pop(abi);
                assert_eq!(reply[0], 1);
                assert_eq!(reply[4], handle + 100);
                assert_eq!(reply[if abi == Abi::R620 { 5 } else { 6 }], 0);
            }
            assert!(!events.pending());
        }
    }

    #[test]
    fn hotplug_waits_for_allocation_and_drops_overflow() {
        let mut events = Events::default();
        let mut hotplug = Hotplug::default();
        hotplug.changed(&mut events, 17, 42);
        events.mask = 1;
        for i in 0..20 {
            hotplug.changed(&mut events, 17, i % 3);
        }
        assert!(!events.pending());
        hotplug.publish(&mut events, 17);
        hotplug.changed(&mut events, 17, 101);
        for i in 0..15 {
            assert_eq!(events.pop(Abi::R620)[4..6], [17, i % 3]);
        }
        assert!(!events.pending());
        hotplug.changed(&mut events, 17, 19);
        for bit in [1, 2, 16] {
            assert_eq!(events.pop(Abi::R615)[4..7], [17, 1, bit]);
        }
        // A failed copy discards the early changes when its slot is reused.
        let mut failed = Hotplug::default();
        failed.changed(&mut events, 18, 9);
        Hotplug::default().publish(&mut events, 19);
        assert!(!events.pending());
    }

    #[test]
    fn failed_allocations_release_the_abi_only_after_the_last_reply() {
        let mut f = FileAbi::default();
        f.begin(Abi::R620).unwrap();
        f.begin(Abi::R620).unwrap();
        f.finish(false);
        assert_eq!(f.begin(Abi::R580), Err(EINVAL));
        f.finish(false);
        assert_eq!(f.current(), Abi::R580);
        f.begin(Abi::R580).unwrap();
        f.finish(true);
        assert_eq!(f.begin(Abi::R620), Err(EINVAL));
    }

    #[test]
    fn mixed_completion_order_preserves_a_successful_620_reply() {
        let mut f = FileAbi::default();
        let abi = Abi::from_version(u32::from_ne_bytes(*b"620."));
        f.begin(abi).unwrap();
        f.begin(abi).unwrap();
        f.finish(true);
        f.finish(false);
        assert_eq!(f.begin(Abi::R580), Err(EINVAL));
        assert_eq!(f.current().translate(57), Ok(59));
        assert_eq!(f.current().translate(62), Ok(65));
        for cmd in [34, 35, 63, 64, 65, u32::MAX] {
            assert_eq!(abi.translate(cmd), Err(EINVAL));
        }
        assert_eq!(Abi::R580.translate(57), Ok(57));
    }

    #[test]
    fn wire_offsets_and_sizes_match_both_releases() {
        for (abi, mode, dynamic, length, buffer, prefix) in [
            (Abi::R580, 720, 37160, 0xce, 0xd1, [0, 7, 1, 4, 1, 1]),
            (Abi::R615, 736, 37168, 0xd6, 0xda, [0, 7, 1, 4, 1, 1]),
            (Abi::R620, 736, 37168, 0xd6, 0xda, [0, 7, 4, 1, 1, 0]),
        ] {
            assert_eq!(abi.mode_request() + 512, mode);
            assert_eq!(abi.dynamic_layout(), (dynamic - 0x818, length, buffer));
            assert_eq!(abi.device_header(7, 4)[..6], prefix);
        }
    }
}
