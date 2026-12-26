// SPDX-License-Identifier: MIT

//! Selects the retained private name for versioned GSP-RM firmware requests.

use core::ffi::CStr;

pub(crate) fn retained_name<'a>(
    stock: &CStr,
    output: &'a mut [u8; 256],
) -> Result<Option<&'a CStr>, ()> {
    let Some(relative) = stock.to_bytes().strip_prefix(b"nvidia/") else {
        return Ok(None);
    };
    if !relative.first().is_some_and(u8::is_ascii_digit) {
        return Ok(None);
    }
    let Some(slash) = relative.iter().position(|byte| *byte == b'/') else {
        return Ok(None);
    };
    let basename = &relative[slash + 1..];
    if basename != b"gsp_tu10x.bin" && basename != b"gsp_ga10x.bin" {
        return Ok(None);
    }

    const PREFIX: &[u8] = b"nvdriver/";
    let Some(length) = PREFIX.len().checked_add(relative.len()) else {
        return Err(());
    };
    if length >= output.len() {
        return Err(());
    }
    output[..PREFIX.len()].copy_from_slice(PREFIX);
    // Keep the kernel object free of compiler-generated memcpy for variable paths.
    for (index, byte) in relative.iter().enumerate() {
        unsafe { core::ptr::write_volatile(output.as_mut_ptr().add(PREFIX.len() + index), *byte) };
    }
    output[length] = 0;
    Ok(Some(CStr::from_bytes_with_nul(&output[..=length]).map_err(|_| ())?))
}

#[cfg(test)]
mod tests {
    use super::retained_name;
    use std::ffi::{CStr, CString};

    #[test]
    fn maps_only_versioned_gsp_images() {
        let mut output = [0u8; 256];
        for (stock, expected) in [
            (c"nvidia/580.178.04/gsp_tu10x.bin", c"nvdriver/580.178.04/gsp_tu10x.bin"),
            (c"nvidia/620.73.04/gsp_ga10x.bin", c"nvdriver/620.73.04/gsp_ga10x.bin"),
            (c"nvidia/620.85.02/gsp_ga10x.bin", c"nvdriver/620.85.02/gsp_ga10x.bin"),
        ] {
            assert_eq!(retained_name(stock, &mut output), Ok(Some(expected)));
        }
        for stock in [
            c"nvidia/gsp_ga10x.bin",
            c"nvidia/latest/gsp_ga10x.bin",
            c"nvidia/580.178.04/booter_load.bin",
            c"other/580.178.04/gsp_ga10x.bin",
        ] {
            assert_eq!(retained_name(stock, &mut output), Ok(None));
        }
    }

    #[test]
    fn rejects_private_name_overflow() {
        let mut output = [0u8; 256];
        let long = CString::new(format!("nvidia/1{}/gsp_ga10x.bin", "x".repeat(240))).unwrap();
        assert_eq!(retained_name(long.as_c_str(), &mut output), Err(()));
        let short = CStr::from_bytes_with_nul(b"nvidia/1/gsp_ga10x.bin\0").unwrap();
        assert_eq!(
            retained_name(short, &mut output).unwrap().unwrap().to_bytes(),
            b"nvdriver/1/gsp_ga10x.bin"
        );
    }
}
