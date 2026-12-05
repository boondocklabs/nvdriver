// SPDX-License-Identifier: MIT

//! Scalar C types whose Itanium encodings differ from Rust's primitives.

macro_rules! c_integer {
    ($name:ident, $base:ty, $encoding:literal) => {
        #[repr(transparent)]
        #[cfi_encoding = $encoding]
        pub(crate) struct $name($base);

        impl From<$base> for $name {
            fn from(value: $base) -> Self {
                Self(value)
            }
        }

        impl From<$name> for $base {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

c_integer!(CChar, core::ffi::c_char, "c");
c_integer!(CUChar, u8, "h");
c_integer!(CInt, i32, "i");
c_integer!(CUInt, u32, "j");
c_integer!(CULLong, u64, "y");
