// SPDX-License-Identifier: MIT
extern crate self as kernel;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static POLLS: AtomicU32 = AtomicU32::new(0);
static SLEEPS: AtomicU32 = AtomicU32::new(0);
static PACKETS: AtomicU32 = AtomicU32::new(0);
static AVI: AtomicU32 = AtomicU32::new(0);
static GCP: AtomicU32 = AtomicU32::new(0);
static WARNINGS: AtomicU32 = AtomicU32::new(0);
static STEP: AtomicU32 = AtomicU32::new(0);
static IDLE: AtomicU32 = AtomicU32::new(0);

mod session {
    pub const NVDISPLAY: u32 = 0x80004;
}

mod bindings {
    pub const TASK_UNINTERRUPTIBLE: u32 = 2;
    pub unsafe fn usleep_range_state(min: u32, max: u32, state: u32) {
        assert_eq!((min, max, state), (1000, 2000, TASK_UNINTERRUPTIBLE));
        super::SLEEPS.fetch_add(1, super::Relaxed);
    }
}

mod pushbuffer {
    use super::*;

    pub fn object_control<T>(client: u32, object: u32, command: u32, p: &mut T) -> u32 {
        assert_eq!((client, object, command), (7, 0x80004, 0xc3700104));
        assert_eq!(size_of::<T>(), 20);
        assert_eq!(STEP.load(Relaxed), 3);
        // SAFETY: The channel record above consists of five u32 fields.
        let words = unsafe { &mut *std::ptr::from_mut(p).cast::<[u32; 5]>() };
        assert_eq!(*words, [0, 0xc57d, 0, 0, 0]);
        assert_eq!(PACKETS.load(Relaxed), 0);
        let n = POLLS.fetch_add(1, Relaxed) + 1;
        words[4] = u32::from(n == IDLE.load(Relaxed));
        u32::from(IDLE.load(Relaxed) == 0)
    }

    pub fn control<T>(client: u32, command: u32, p: &mut T) -> u32 {
        assert_eq!((client, command), (7, 0x730288));
        assert_eq!(size_of::<T>(), 60);
        // SAFETY: The repr(C) packet is exactly 60 initialized bytes.
        let bytes = unsafe { &*std::ptr::from_mut(p).cast::<[u8; 60]>() };
        let avi = PACKETS.fetch_add(1, Relaxed) == 0;
        let mut expected = [0u8; 60];
        expected[4..8].copy_from_slice(&0x2000u32.to_le_bytes());
        expected[8] = 1;
        expected[12] = if avi { 17 } else { 10 };
        expected[16] = 2;
        expected[21..25].copy_from_slice(if avi {
            &[0x82, 2, 13, 0x6f]
        } else {
            &[3, 0, 0, 16]
        });
        assert_eq!(*bytes, expected);
        assert_eq!(STEP.fetch_add(1, Relaxed), if avi { 3 } else { 4 });
        if avi {
            AVI.load(Relaxed)
        } else {
            GCP.load(Relaxed)
        }
    }
}

macro_rules! pr_warn {
    ($fmt:literal, $client:expr) => {{ assert_ne!($client, 0); }};
    ($fmt:literal, $head:expr, $avi:expr, $gcp:expr) => {{
        assert_eq!(
            ($head, $avi, $gcp),
            (2, AVI.load(Relaxed), GCP.load(Relaxed))
        );
        WARNINGS.fetch_add(1, Relaxed);
    }};
}
pub(crate) use pr_warn;

const DP: u32 = 1;
const HDMI: u32 = 2;
const CORE_UPDATE: u32 = 0x80;
struct Stream<'a> {
    control: u32,
    put: &'a mut u32,
}
impl Stream<'_> {
    fn emit(&mut self, commands: &[(u32, u32)]) {
        assert_eq!(STEP.fetch_add(1, Relaxed), 0);
        assert_eq!(commands, &[(CORE_UPDATE, 1)]);
        *self.put += 8;
    }
    fn kickoff(&self) {
        assert_eq!(STEP.fetch_add(1, Relaxed), 1);
        assert_eq!(*self.put, 8);
    }
}
fn wait_idle(control: u32, put: u32) -> bool {
    assert_eq!(STEP.fetch_add(1, Relaxed), 2);
    assert_eq!((control, put), (1, 8));
    true
}
struct Caps {
    is_gsp_rm: u8,
    core_channel_class: u32,
}
struct Display {
    h_client: u32,
    caps: Caps,
}
struct Commit {
    connector_type: u32,
    display: u32,
    head: u32,
    audio_eld: [u8; 96],
}
struct Head {
    active: bool,
}
impl audio::Transport for Display {
    fn stream(&self, cmd: u32, data: [u32; 3]) -> bool {
        assert_eq!(STEP.fetch_add(1, Relaxed), 5);
        assert_eq!((cmd, data), (0x00730275, [0, 0x2000, 0]));
        true
    }
    fn eld(&self, data: [u8; 120]) -> bool {
        assert_eq!(STEP.fetch_add(1, Relaxed), 6);
        assert_eq!(data[112], 3);
        true
    }
}

fn main() {
    for ((ready, polls, sleeps), (avi, gcp)) in [
        ((1, 1, 0), (0, 0)),
        ((4, 4, 3), (0x1f, 0)),
        ((0, 1, 0), (0, 0x56)),
        ((251, 250, 250), (0x1f, 0x56)),
    ] {
        AVI.store(avi, Relaxed);
        GCP.store(gcp, Relaxed);
        IDLE.store(ready, Relaxed);
        let display = &Display {
            h_client: 7,
            caps: Caps {
                is_gsp_rm: 1,
                core_channel_class: 0xc57d,
            },
        };
        let class = display.caps.core_channel_class;
        let mut commit = Commit {
            connector_type: HDMI,
            display: 0x2000,
            head: 2,
            audio_eld: [0; 96],
        };
        commit.audio_eld[0] = 16;
        commit.audio_eld[2] = 4;
        let mut stream = Stream {
            control: 1,
            put: &mut 0,
        };
        let mut audio = audio::Audio::default();
        let state = Head { active: true };
        let index = commit.head as usize;
        // COMMIT_CORE
        for _ in 0..2 {
            // Replay an unchanged flip. The second update must send no controls.
            // UPDATE_AUDIO
        }
        assert_eq!(STEP.swap(0, Relaxed), 7);
        assert_eq!(WARNINGS.swap(0, Relaxed), u32::from(avi != 0 || gcp != 0));
        assert_eq!(POLLS.swap(0, Relaxed), polls);
        assert_eq!(SLEEPS.swap(0, Relaxed), sleeps);
        assert_eq!(PACKETS.swap(0, Relaxed), 2);
    }
}
