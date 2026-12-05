// SPDX-License-Identifier: MIT

//! Linux x86-64 and arm64 RMAPI ioctl envelopes.

const XFER: u32 = 211;
const MAX_BYTES: u32 = 16_384;

#[repr(C)]
pub(super) struct Request {
    pub(super) command: u32,
    pub(super) size: u32,
    pub(super) pointer: u64,
}

const _: () = assert!(core::mem::size_of::<Request>() == 16);

impl Request {
    pub(super) fn decode(
        ioctl: u32,
        pointer: u64,
        copy_header: impl FnOnce(u64, &mut [u8; 16]) -> bool,
    ) -> Result<Self, i32> {
        // Both supported architectures use the asm-generic _IOC field layout.
        if (ioctl >> 8) & 0xff != u32::from(b'F') {
            return Err(-25);
        }
        if ioctl >> 30 != 3 {
            return Err(-22);
        }
        let mut request = Self {
            command: ioctl & 0xff,
            size: (ioctl >> 16) & 0x3fff,
            pointer,
        };
        if request.command == XFER {
            let mut header = [0; 16];
            if request.size as usize != header.len() {
                return Err(-22);
            }
            if !copy_header(pointer, &mut header) {
                return Err(-14);
            }
            // All fields are integers, and the initialized header has the
            // same native-endian layout as Request.
            request = unsafe { header.as_ptr().cast::<Self>().read_unaligned() };
            if request.command == XFER || request.command > u32::from(u8::MAX) {
                return Err(-22);
            }
        }
        if request.size > MAX_BYTES {
            return Err(-22);
        }
        Ok(request)
    }
}
