//! GP104 PMU unit 0x0c image registration.
//!
//! The GTX 1070 stock 580.178.04 trace posts this request immediately after
//! the unit 0x0c class-0 board group. The two words are the values recorded
//! in the request, without assuming whether the second is an end or a size.
//! The same card's PMU accepted it when Selkirk staged the captured surface
//! region. Acceptance alone did not change the memory clock selector.

use crate::le;

pub const IMAGE_OFFSET: u32 = 0x38000;
pub const IMAGE_FIELD: u32 = 0x3d000;
pub const REQUEST_BYTES: usize = 0x1c;

pub fn register_request() -> [u8; REQUEST_BYTES] {
    let mut request = [0u8; REQUEST_BYTES];
    request[1] = 0x0c;
    request[2] = 1;
    le::set::u32(&mut request, 0x14, IMAGE_OFFSET);
    le::set::u32(&mut request, 0x18, IMAGE_FIELD);
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_matches_stock_request_at_22_963007() {
        let mut request = register_request();
        // Transport writes the stock status preset before submission.
        request[4] = 0x1b;
        assert_eq!(
            request,
            [
                0, 0x0c, 1, 0, 0x1b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 3, 0, 0,
                0xd0, 3, 0,
            ]
        );
    }
}
