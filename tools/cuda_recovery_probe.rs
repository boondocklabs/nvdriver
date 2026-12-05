// SPDX-License-Identifier: MIT
//! Process and digest helpers used by the CUDA recovery probes.
use crate::cuda_uvm_probe::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

pub const FNV_OFFSET: u32 = 2166136261;

pub fn fnv_word(hash: u32, word: u32) -> u32 {
    (hash ^ word).wrapping_mul(16777619)
}

const SIGALRM: c_int = 14;

unsafe extern "C" {
    fn signal(signum: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn alarm(seconds: c_uint) -> c_uint;
    fn write(fd: c_int, buf: *const c_void, length: usize) -> isize;
    fn _exit(status: c_int) -> !;
    fn dlerror() -> *const c_char;
}

extern "C" fn on_alarm(_: c_int) {
    const MESSAGE: &[u8] = b"{\"passed\":false,\"error\":\"watchdog_timeout\"}\n";
    // Use only async-signal-safe calls. CUDA may be blocked with locks held.
    unsafe {
        write(1, MESSAGE.as_ptr().cast(), MESSAGE.len());
        _exit(124);
    }
}

pub struct Watchdog;

impl Watchdog {
    pub fn start(seconds: u32) -> Self {
        unsafe { signal(SIGALRM, on_alarm) };
        Self::arm(seconds);
        Self
    }

    pub fn arm(seconds: c_uint) {
        unsafe { alarm(seconds) };
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        Self::arm(0);
    }
}

pub fn load<T>(
    load_api: impl FnOnce(&Library) -> Result<T, String>,
) -> Result<(Library, T), String> {
    let library = Library::open_path(c"libcuda.so.1", false)
        .map_err(|error| format!("dlopen(libcuda.so.1) failed: {error}"))?;
    let api = load_api(&library).map_err(|error| {
        let Some(name) = error.strip_prefix("missing symbol: ") else {
            return error;
        };
        // Library::symbol does not consume dlerror when lookup fails.
        let detail = unsafe { dlerror() };
        if detail.is_null() {
            error
        } else {
            format!(
                "dlsym({name}) failed: {}",
                unsafe { CStr::from_ptr(detail) }.to_string_lossy()
            )
        }
    })?;
    Ok((library, api))
}

pub fn fnv_words(words: impl IntoIterator<Item = u32>) -> u32 {
    words.into_iter().fold(FNV_OFFSET, fnv_word)
}

pub fn expected_digest(count: u32, seed: u32) -> u32 {
    fnv_words((0..count).map(|index| index.wrapping_mul(2654435761) ^ seed ^ 0xa5a55a5a))
}
