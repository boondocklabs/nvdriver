// SPDX-License-Identifier: MIT

//! Explicit kernel memory operations used where LLVM would emit libcalls.

/// Copy len bytes between disjoint, valid memory ranges.
///
/// # Safety
/// The source and destination must be valid for len bytes and must not overlap.
#[inline(never)]
pub(crate) unsafe fn copy_bytes(dst: *mut u8, src: *const u8, len: usize) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!(
            "cld",
            "rep movsb",
            inout("rdi") dst => _,
            inout("rsi") src => _,
            inout("rcx") len => _,
            options(nostack)
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    for index in 0..len {
        unsafe {
            core::ptr::write_volatile(dst.add(index), core::ptr::read_volatile(src.add(index)));
        }
    }
}

/// Fill len bytes of valid memory with value.
///
/// # Safety
/// The destination must be valid for len bytes.
#[inline(never)]
pub(crate) unsafe fn fill_bytes(dst: *mut u8, value: u8, len: usize) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!(
            "cld",
            "rep stosb",
            inout("rdi") dst => _,
            inout("rcx") len => _,
            in("al") value,
            options(nostack)
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    for index in 0..len {
        unsafe { core::ptr::write_volatile(dst.add(index), value) };
    }
}

#[cfg(test)]
mod tests {
    use super::{copy_bytes, fill_bytes};

    #[test]
    fn copy_and_fill_with_unaligned_lengths() {
        let source = [0x5a_u8; 37];
        let mut target = [0_u8; 37];
        unsafe { copy_bytes(target.as_mut_ptr().add(1), source.as_ptr().add(2), 29) };
        assert_eq!(&target[1..30], &source[2..31]);
        unsafe { fill_bytes(target.as_mut_ptr().add(3), 0xa5, 27) };
        assert_eq!(&target[3..30], &[0xa5; 27]);
    }
}
