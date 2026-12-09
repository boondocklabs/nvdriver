//! GP104 PMU system-buffer placement and registration request.
//!
//! The GTX 1070 stock 580.178.04 trace maps a 0x19d0-byte buffer at PMU
//! VA 0x4208000, then posts this unit-4 request. These bytes are from that
//! request, except the queue transport's status preset at offset 4. The
//! firmware accepted the request on the same card after Selkirk mapped the
//! buffer. Its role in memory reclocking is not yet established.

use crate::le;

pub const BUFFER_VA: u32 = 0x420_8000;
pub const SECOND_VA: u32 = 0x420_a000;
pub const BUFFER_BYTES: u32 = 0x19d0;
pub const SECOND_BYTES: u32 = 0x1f5b0;
// Stock command heap allocation is 84 bytes. With the transport's rounded
// 0x17-byte overhead, this is the 0x40-byte request at 22.978567 s.
pub const REQUEST_BYTES: usize = 0x40;

pub fn register_request() -> [u8; REQUEST_BYTES] {
    let mut request = [0u8; REQUEST_BYTES];
    request[1] = 4;
    le::set::u32(&mut request, 0x14, BUFFER_VA);
    le::set::u32(&mut request, 0x1c, 0x2000_0000 | BUFFER_BYTES);
    le::set::u32(&mut request, 0x28, 0x780);
    request[0x30] = 1;
    le::set::u32(&mut request, 0x34, 0x780);
    le::set::u32(&mut request, 0x38, 0x1200);
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_matches_the_stock_gp104_request() {
        // The first 64 bytes of the request at stock trace time 22.978567 s.
        // Offset 4 is set to 0x1b by pmu_fbq::Transport before submission.
        let expected = [
            0x00, 0x04, 0x00, 0x00, 0x1b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x20, 0x04, 0x00, 0x00, 0x00, 0x00,
            0xd0, 0x19, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x07,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x80, 0x07, 0x00, 0x00,
            0x00, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let mut request = register_request();
        request[4] = 0x1b;
        assert_eq!(&request[..expected.len()], expected);
        assert!(request[expected.len()..].iter().all(|&byte| byte == 0));
    }
}
