//! Transcription of inferred GV100 ASPM policy and alarm callbacks.
//! Replaces the original byte buffers with typed fields from the same offsets.

struct State {
    flags: u32,
    phase: u32,
    saved_up: u32,
    saved_down: u32,
    calls: [u32; 2],
    count: usize,
    armed: u32,
}

impl State {
    fn new(flags: u32, phase: u32, saved_up: u32, saved_down: u32) -> Self {
        Self {
            flags,
            phase,
            saved_up,
            saved_down,
            calls: [0; 2],
            count: 0,
            armed: 0,
        }
    }

    fn record(&mut self, port: u32, enabled: u32) {
        self.calls[self.count] = 8 | (port << 1) | u32::from(enabled != 0);
        self.count += 1;
    }

    // _nv012121rm
    fn apply_ports(&mut self, upstream: u32, downstream: u32) {
        if self.flags & 2 != 0 {
            self.record(1, upstream);
        }
        if self.flags & 1 != 0 {
            self.record(0, downstream);
        }
    }

    // _nv012119rm
    fn apply_policy(&mut self) {
        if self.flags & 3 != 0 {
            match (self.flags >> 4) & 3 {
                2 => self.apply_ports((self.saved_up >> 1) & 1, (self.saved_down >> 1) & 1),
                0 => self.apply_ports(1, 1),
                _ => {}
            }
        }
    }

    // _nv012120rm
    fn alarm(&mut self, busy: bool) {
        if self.phase == 1 {
            self.apply_policy();
        } else {
            if !busy {
                self.phase = 1;
            }
            self.armed += 1;
        }
    }
}

fn main() {
    if std::env::args_os().len() > 1 {
        for flags in [
            0, 1, 2, 3, 0x11, 0x21, 0x22, 0x23, 0x31, 0x103, 0x123, 0x133,
        ] {
            for phase in 0..3 {
                for busy in 0..2 {
                    for up in 0..4 {
                        for down in 0..4 {
                            let mut state = State::new(flags, phase, up, down);
                            state.alarm(busy != 0);
                            let [first, second] = state.calls;
                            println!(
                                "{flags},{up},{down},{phase},{busy},{},{first},{second},{}",
                                state.phase, state.armed
                            );
                        }
                    }
                }
            }
        }
    } else {
        for flags in 0..512 {
            for up in 0..4 {
                for down in 0..4 {
                    let mut state = State::new(flags, 0, up, down);
                    state.apply_policy();
                    let [first, second] = state.calls;
                    println!("{flags},{up},{down},{first},{second}");
                }
            }
        }
    }
}
