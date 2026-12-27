// SPDX-License-Identifier: MIT
use std::ffi::{c_int, CStr, CString};

/// Retarget the PTX header for pre-Volta hardware. The instruction body stays byte-identical.
pub(crate) fn ptx_for_device(source: &CStr, major: c_int, minor: c_int) -> CString {
    let mut bytes = source.to_bytes().to_vec();
    if (1..7).contains(&major) && (0..=9).contains(&minor) {
        if let Some(at) = bytes
            .windows(b".target sm_70\n".len())
            .position(|w| w == b".target sm_70\n")
        {
            bytes[at + b".target sm_".len()] = b'0' + major as u8;
            bytes[at + b".target sm_".len() + 1] = b'0' + minor as u8;
        }
    }
    CString::new(bytes).expect("PTX contains no NUL")
}
