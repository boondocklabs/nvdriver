// SPDX-License-Identifier: MIT

//! C scalar types at the unnormalized KCFI boundary.
//! The transparent wrappers preserve the ABI and use the Itanium spellings
//! that Clang hashes for C int (i) and unsigned int (j).

#[repr(transparent)]
#[cfi_encoding = "i"]
pub(super) struct CInt(i32);

impl From<i32> for CInt {
    fn from(value: i32) -> Self {
        Self(value)
    }
}

#[repr(transparent)]
#[cfi_encoding = "j"]
pub(super) struct CUnsigned(u32);

impl From<u32> for CUnsigned {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<CUnsigned> for u32 {
    fn from(value: CUnsigned) -> Self {
        value.0
    }
}
