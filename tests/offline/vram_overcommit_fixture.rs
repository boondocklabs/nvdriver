// SPDX-License-Identifier: MIT
//! Host memory stands in for device buffers. These tests never load a driver.
use super::*;

struct Fake<const CAP_MIB: usize, const CORRUPT: bool> {
    host: Vec<u8>,
    buffers: Vec<Vec<u8>>,
    free: usize,
}

impl<const CAP_MIB: usize, const CORRUPT: bool> Backend for Fake<CAP_MIB, CORRUPT> {
    type Handle = usize;
    fn open(opts: &Options) -> Result<(Self, String, u64), String> {
        let uuid = opts.identify([0x42; 16])?;
        Ok((
            Self {
                host: vec![0; opts.chunk],
                buffers: Vec::new(),
                free: CAP_MIB * MIB,
            },
            uuid,
            4 * MIB as u64,
        ))
    }
    fn staging(&mut self) -> &mut [u8] {
        &mut self.host
    }
    fn alloc(&mut self, bytes: usize) -> Result<Allocation<usize>, String> {
        if self.free < bytes {
            return Ok(Allocation::Refused(2));
        }
        self.free -= bytes;
        let handle = self.buffers.len();
        self.buffers.push(vec![0; bytes]);
        Ok(Allocation::Buffer(handle))
    }
    fn copy(&mut self, op: Transfer<usize>, bytes: usize) -> Result<(), String> {
        match op {
            Transfer::Upload(dst) => {
                if dst > 1 {
                    assert_eq!(
                        self.host[..4096],
                        self.buffers[dst - 1][SHIFT..SHIFT + 4096]
                    );
                }
                self.buffers[dst].copy_from_slice(&self.host[..bytes]);
            }
            Transfer::Local(src, dst) => {
                assert_eq!(dst, 0);
                let (scratch, chunks) = self.buffers.split_first_mut().unwrap();
                assert_eq!(bytes, scratch.len());
                scratch.copy_from_slice(&chunks[src - 1]);
            }
            Transfer::Download(src) => {
                assert!(self.host[..bytes].iter().all(|b| *b == 0));
                self.host[..bytes].copy_from_slice(&self.buffers[src]);
                if CORRUPT && src == 1 {
                    self.host[bytes - 1] ^= 1;
                }
            }
        }
        Ok(())
    }
    fn evictions(&self) -> Result<Option<(i32, i32)>, String> {
        Ok(Some((3, 9)))
    }
}

fn args(s: &str) -> Result<Options, String> {
    Options::parse(s.split_whitespace().map(str::to_owned))
}

#[test]
fn checks_device_and_sizes_before_allocating() {
    for s in [
        "",
        "unknown",
        "vk -c 3",
        "cuda -l 1",
        "gl -l 1073741825",
        "gl -s",
    ] {
        assert!(args(s).is_err());
    }
    let o = args("cuda -u 42424242424242424242424242424242 -s 0x1a").unwrap();
    assert_eq!(o.seed, 26);
    assert_eq!(o.identify([0x42; 16]).unwrap(), "42".repeat(16));
    assert!(o.identify([0; 16]).is_err());
    assert!(o.identify([0xff; 16]).is_err());
}

#[test]
fn partial_final_chunk_and_eviction_telemetry() {
    let mut out = Vec::new();
    let opts = args("gl -c 4 -w").unwrap();
    assert_eq!(run::<Fake<10, false>>(&opts, &b"\n\n"[..], &mut out), Ok(0));
    let text = String::from_utf8(out).unwrap();
    let mut lines = text.lines();
    let filled = lines.next().unwrap();
    assert!(filled.contains(r#""held_mib": 6, "chunks": 2, "refused": 0"#));
    assert!(filled.contains(r#""evictions": 3, "evicted_mib": 9"#));
    assert!(lines.next().unwrap().contains(r#""bad_chunks": 0"#));
    assert!(lines.next().is_none());
}

#[test]
fn refusal_splits_chunks_and_counts_only_held_memory() {
    let opts = args("vk -c 4 -l 12").unwrap();
    for (cap, held) in [(6, 2), (4, 0)] {
        let mut out = Vec::new();
        let result = if cap == 6 {
            run::<Fake<6, false>>(&opts, io::empty(), &mut out)
        } else {
            run::<Fake<4, false>>(&opts, io::empty(), &mut out)
        };
        assert_eq!(result, Ok(0));
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(&format!(r#""held_mib": {held},"#)));
        assert!(text.contains(r#""refused": 2"#));
        assert!(text.contains(r#""local_min_gbs": 0.0"#));
    }
    assert!(run::<Fake<2, false>>(&opts, io::empty(), io::sink()).is_err());
}

#[test]
fn corruption_and_missing_acknowledgements_are_failures() {
    let opts = args("cuda -c 2 -w").unwrap();
    let mut out = Vec::new();
    assert_eq!(run::<Fake<8, true>>(&opts, &b"\n\n"[..], &mut out), Ok(1));
    assert!(String::from_utf8(out)
        .unwrap()
        .contains(r#""bad_chunks": 1"#));
    for (input, phase) in [("", "before"), ("\n", "after")] {
        let error = run::<Fake<4, false>>(&opts, input.as_bytes(), io::sink()).unwrap_err();
        assert!(error.contains(phase));
    }
}
