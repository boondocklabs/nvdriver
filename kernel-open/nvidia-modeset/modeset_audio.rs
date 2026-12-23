// SPDX-License-Identifier: MIT
//! Display-scoped audio programming. The KMS lock serializes all four heads.
use super::{DP, HDMI};

pub(super) const ELD: u32 = 0x0073_1144;
const ENABLE: u32 = 0x0073_1150;
const HDMI_MUTE: u32 = 0x0073_0275;
const DP_MUTE: u32 = 0x0073_1359;

pub(super) trait Transport {
    fn stream(&self, command: u32, params: [u32; 3]) -> bool;
    fn eld(&self, params: [u8; 120]) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Sink {
    id: u32,
    dp: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Eld([u8; 96]);

impl Eld {
    fn parse(raw: &[u8; 96], sink: Sink) -> Option<Self> {
        let len = (4 + usize::from(raw[2]) * 4).min(raw.len());
        if !matches!(raw[0] >> 3, 2 | 31) || len < 20 {
            return None;
        }
        let mut bytes = [0; 96];
        bytes[..len].copy_from_slice(&raw[..len]);
        bytes[5] = (bytes[5] & !12) | (u8::from(sink.dp) << 2);
        bytes[8..16].copy_from_slice(&u64::from(sink.id).to_le_bytes());
        Some(Self(bytes))
    }

    fn frequency(&self) -> u8 {
        let name = usize::from(self.0[4] & 31);
        if name > 16 {
            return 3;
        }
        let len = (4 + usize::from(self.0[2]) * 4).min(96);
        let descriptors = self.0.get(20 + name..len).unwrap_or_default();
        let rates = descriptors
            .chunks_exact(3)
            .take(usize::from(self.0[5] >> 4))
            .filter(|sad| sad[0] != 0)
            .fold(0u8, |mask, sad| mask | (sad[1] & 127));
        if rates == 0 {
            3
        } else {
            8 - rates.leading_zeros() as u8
        }
    }
}

impl Sink {
    fn mute(self, rm: &impl Transport, muted: bool) -> bool {
        rm.stream(
            if self.dp { DP_MUTE } else { HDMI_MUTE },
            [0, self.id, muted as u32],
        )
    }
    fn caps(self, rm: &impl Transport, data: Option<Eld>, present: bool) -> bool {
        let mut packet = [0u8; 120];
        packet[4..8].copy_from_slice(&self.id.to_le_bytes());
        packet[112] = u8::from(present);
        if let Some(eld) = data {
            packet[8] = 96;
            packet[12..108].copy_from_slice(&eld.0);
            packet[108] = eld.frequency();
            packet[112] |= 2;
        }
        rm.eld(packet)
    }
}

#[derive(Default, Clone, Copy)]
struct State {
    sink: Option<Sink>,
    active: Option<Eld>,
    clear: bool,
    mute: bool,
    disable: bool,
}

impl State {
    fn disable(&mut self, rm: &impl Transport, keep_present: bool) {
        let Some(sink) = self.sink else { return };
        self.active = None;
        if self.clear && sink.caps(rm, None, keep_present) && !keep_present {
            self.clear = false;
        }
        if self.mute && sink.mute(rm, true) {
            self.mute = false;
        }
        if self.disable && rm.stream(ENABLE, [0, sink.id, 0]) {
            self.disable = false;
        }
        if !self.clear && !self.mute && !self.disable {
            self.sink = None;
        }
    }
}

#[derive(Default)]
pub(super) struct Audio([State; 4]);

impl Audio {
    pub(super) fn disable(&mut self, rm: &impl Transport, head: usize, next: u32) {
        let state = &mut self.0[head];
        state.disable(rm, state.sink.is_some_and(|s| s.id == next));
    }

    pub(super) fn update(
        &mut self,
        rm: &impl Transport,
        head: usize,
        id: u32,
        kind: u32,
        raw: &[u8; 96],
    ) {
        let sink = Sink { id, dp: kind == DP };
        let data = if id != 0 && matches!(kind, HDMI | DP) {
            Eld::parse(raw, sink)
        } else {
            None
        };
        if self.0[head].sink.is_some_and(|old| old.id != id) {
            self.0[head].disable(rm, false);
            if self.0[head].sink.is_some() {
                return;
            }
        }
        // A display may move before the old head receives its disable.
        // Transfer unacknowledged cleanup even when the new EDID lacks audio.
        for other in 0..4 {
            if other != head && self.0[other].sink.is_some_and(|old| old.id == id) {
                if data.is_none() {
                    self.0[other].disable(rm, false);
                }
                self.0[head] = core::mem::take(&mut self.0[other]);
                self.0[head].active = None;
                if data.is_none() {
                    return;
                }
            }
        }
        let state = &mut self.0[head];
        if state.sink.is_some_and(|old| old != sink) {
            state.disable(rm, false);
            if state.sink.is_some() {
                return;
            }
        }
        let Some(eld) = data else {
            state.disable(rm, false);
            return;
        };
        if state.active == Some(eld) {
            return;
        }
        state.active = None;
        if sink.dp {
            if !rm.stream(ENABLE, [0, id, 1]) {
                return;
            }
            state.sink = Some(sink);
            state.disable = true;
        }
        if !sink.mute(rm, false) {
            return;
        }
        state.sink = Some(sink);
        state.mute = true;
        if sink.caps(rm, Some(eld), true) {
            state.clear = true;
            state.active = Some(eld);
        }
    }
}
