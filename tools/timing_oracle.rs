// SPDX-FileCopyrightText: Copyright (c) 1993-2025 NVIDIA CORPORATION & AFFILIATES. All rights reserved.
// SPDX-License-Identifier: MIT
//! Independent timing policies from the archived NVIDIA 580.178.04 oracles.
//! Clock and scheduler inputs reproduce the fixtures that recorded the C vectors.

const OK: u64 = 0;
const INVALID_STATE: u64 = 0x40;
const TIMEOUT: u64 = 0x65;
const DEFAULT_MODE: u64 = 1;
const USE_THREAD_STATE: u64 = 2;
const BYPASS_THREAD_STATE: u64 = 4;
const OS_TIMER: u64 = 8;
const OS_DELAY: u64 = 16;
const GPU_TIMER: u64 = 32;
const GPU_DELAY: u64 = 128;

fn host_time() {
    let durations = [
        0,
        1,
        999,
        1000,
        1001,
        19999,
        20000,
        20001,
        1000000,
        50000000,
        u32::MAX - 1,
        u32::MAX,
    ];
    for context in 0..16 {
        for operation in 0..3 {
            let inputs = if operation == 1 {
                &durations[..1]
            } else {
                &durations[..]
            };
            for &duration in inputs {
                let (status, ms, us, schedules, diagnostics) = if operation == 1 {
                    if context & 14 == 0 {
                        (OK, 0, 0, 1, 0)
                    } else {
                        (22, 0, 0, 0, 1)
                    }
                } else {
                    let us = if operation == 2 {
                        (duration / 1000).max(1)
                    } else {
                        duration
                    };
                    if context & 1 != 0 && us > 20_000 {
                        (65_535, 0, 0, 0, 0)
                    } else {
                        (OK, us / 1000, us % 1000, 0, 0)
                    }
                };
                println!(
                    "{operation},{context},{duration},{status},{ms},{us},{schedules},{diagnostics}"
                );
            }
        }
    }
}

fn local_timeout(flags: u64, remaining: &mut u64) -> u64 {
    if flags & OS_TIMER != 0 || flags & GPU_TIMER != 0 && flags & OS_DELAY == 0 {
        if 2000 >= *remaining {
            TIMEOUT
        } else {
            OK
        }
    } else if flags & OS_DELAY != 0 || flags & GPU_DELAY != 0 {
        let delay = if flags & OS_DELAY != 0 { 100 } else { 5 };
        *remaining = remaining.saturating_sub(delay);
        if *remaining == 0 {
            TIMEOUT
        } else {
            OK
        }
    } else {
        INVALID_STATE
    }
}

fn gpu_timeout() {
    const MODES: [u64; 8] = [0, 8, 16, 32, 128, 24, 40, 160];
    for mode in MODES {
        for extra in 0..32 {
            let flags = mode | extra & 7 | (extra & 8) << 3 | (extra & 16) << 4;
            for requested in [0, 1, 200] {
                for thread_status in [OK, INVALID_STATE, TIMEOUT] {
                    let mut flags_set = flags;
                    if flags & DEFAULT_MODE != 0
                        || flags & (OS_TIMER | OS_DELAY | GPU_TIMER | GPU_DELAY) == 0
                    {
                        flags_set |= OS_TIMER;
                    }
                    let delay = if requested == 0 {
                        if flags_set & BYPASS_THREAD_STATE == 0
                            && flags_set & (OS_TIMER | OS_DELAY) != 0
                        {
                            flags_set |= USE_THREAD_STATE;
                        }
                        17
                    } else {
                        requested
                    };
                    let (initial, gpu) = if flags_set & OS_TIMER != 0 {
                        (1100 + delay * 1000, 0)
                    } else if flags_set & GPU_TIMER != 0 {
                        (1000 + delay * 1000, 2)
                    } else if flags_set & GPU_DELAY != 0 {
                        (delay, 2)
                    } else {
                        (delay, 0)
                    };

                    let mut remaining = initial;
                    let mut updated = flags_set;
                    let thread_only = flags_set & USE_THREAD_STATE != 0;
                    let mut status = if thread_only {
                        OK
                    } else {
                        local_timeout(flags_set, &mut remaining)
                    };
                    if status == TIMEOUT {
                        updated |= 1 << 30;
                    } else if flags_set & BYPASS_THREAD_STATE == 0 {
                        status = thread_status;
                        if status == TIMEOUT {
                            updated |= 1 << 31;
                        } else if status != OK && thread_only {
                            status = local_timeout(flags_set, &mut remaining);
                            if status == TIMEOUT {
                                updated |= 1 << 30;
                            }
                        }
                    }
                    println!("({requested},{flags},{thread_status},{initial},{flags_set},{gpu},{status},{remaining},{updated}),");
                }
            }
        }
    }
}

#[derive(Default)]
struct ThreadClock {
    entered: u64,
    non_compute: u64,
    compute: u64,
    next_yield: u64,
}

impl ThreadClock {
    fn init(&mut self, mode: u64, flags: u64, override_ms: u64, now: u64) -> u64 {
        let (mut non_compute, mut compute) = if flags & 15 != 0 { (500, 500) } else { (1, 2) };
        if self.entered == 0 {
            self.entered = now;
        }
        if override_ms != 0 {
            non_compute = override_ms;
            compute = override_ms;
        }
        if flags & 128 != 0 {
            non_compute = non_compute.max(60_000);
            compute = compute.max(60_000);
        }
        self.next_yield = now + 2_000_000_000;
        if mode & OS_TIMER != 0 {
            self.non_compute = now.wrapping_add(non_compute.wrapping_mul(1_000_000));
            self.compute = now.wrapping_add(compute.wrapping_mul(1_000_000));
        } else if mode & OS_DELAY != 0 {
            self.non_compute = non_compute.wrapping_mul(1000);
            self.compute = compute.wrapping_mul(1000);
        } else {
            return INVALID_STATE;
        }
        OK
    }
}

fn thread_timeout() {
    for mode in [0, 8, 16, 24] {
        for flags in [0, 1, 2, 4, 8, 128, 129] {
            for override_ms in [0, 1, 90_000, u64::MAX] {
                for entry in [0, 99] {
                    let mut clock = ThreadClock {
                        entered: entry,
                        ..ThreadClock::default()
                    };
                    let status = clock.init(mode, flags, override_ms, 1000);
                    println!(
                        "I {mode},{flags},{override_ms},{entry},{status},{},{},{},{}",
                        clock.entered, clock.non_compute, clock.compute, clock.next_yield
                    );
                }
            }
        }
    }

    const NOW: u64 = 5_000_000;
    for mode in [0, 8, 16, 24] {
        for setup in [3, 67, 19] {
            for remaining in [0, 100, 10_000_000] {
                for mask in [0, 1] {
                    for attached in [0, 1] {
                        for present in [0, 1] {
                            let mut clock = ThreadClock {
                                entered: 1000,
                                non_compute: remaining,
                                compute: remaining,
                                next_yield: 0,
                            };
                            let mut elapsed_us = 0;
                            let flags = 32;
                            let status = if present == 0 {
                                INVALID_STATE
                            } else if attached == 0 {
                                TIMEOUT
                            } else {
                                elapsed_us = (NOW - clock.entered) / 1000;
                                let deadline = if mask == 0 {
                                    &mut clock.non_compute
                                } else {
                                    &mut clock.compute
                                };
                                let status = if mode & OS_TIMER != 0 {
                                    if NOW >= *deadline {
                                        TIMEOUT
                                    } else {
                                        OK
                                    }
                                } else if mode & OS_DELAY != 0 {
                                    *deadline = deadline.saturating_sub(100);
                                    if *deadline == 0 {
                                        TIMEOUT
                                    } else {
                                        OK
                                    }
                                } else {
                                    INVALID_STATE
                                };
                                if status == TIMEOUT && setup & 64 != 0 {
                                    clock.init(mode, flags, 0, NOW);
                                }
                                status
                            };
                            println!("C {mode},{setup},{remaining},{mask},{attached},{present},{status},{elapsed_us},{flags},{},{},{},{}", clock.entered, clock.non_compute, clock.compute, clock.next_yield);
                        }
                    }
                }
            }
        }
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("host") => host_time(),
        Some("gpu") => gpu_timeout(),
        Some("thread") => thread_timeout(),
        _ => panic!("expected host, gpu, or thread"),
    }
}
