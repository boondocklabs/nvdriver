// SPDX-License-Identifier: GPL-2.0-only
//! Unambiguous release hints from executable libcuda mappings.

#[derive(Default)]
pub(crate) struct CallerVersion {
    bytes: [u8; 14],
    len: usize,
}

impl CallerVersion {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// Stop the scan on conflicting releases. Multiple segments of one DSO are fine.
    pub(crate) fn observe(&mut self, name: &[u8]) -> bool {
        let Some(release) = name.strip_prefix(b"libcuda.so.") else {
            return true;
        };
        let mut parts = release.split(|&c| c == b'.');
        let digits = |s: &[u8]| (1..=4).contains(&s.len()) && s.iter().all(u8::is_ascii_digit);
        if !parts.next().is_some_and(|s| s.len() >= 3 && digits(s))
            || !parts.next().is_some_and(digits)
            || parts.next().is_some_and(|s| !digits(s))
            || parts.next().is_some()
        {
            return true;
        }
        if self.len != 0 && self.bytes() != release {
            self.len = 0;
            return false;
        }
        for (dst, &src) in self.bytes.iter_mut().zip(release) {
            *dst = src;
        }
        self.len = release.len();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::CallerVersion;
    #[test]
    fn reject_aliases_and_malformed_releases() {
        let mut hint = CallerVersion::default();
        for name in [
            "libcuda.so.1",
            "libcuda.so.61.0",
            "libcuda.so.610.0.",
            "libcuda.so.610..1",
            "libcuda.so.610.1.2.3",
            "libcuda.so.610.12345",
            "libcuda.so.610.1-beta",
            "libcudart.so.610.1",
        ] {
            assert!(hint.observe(name.as_bytes()));
            assert!(hint.bytes().is_empty());
        }
        assert!(hint.observe(b"libcuda.so.1234.1234.1234"));
        assert_eq!(hint.bytes(), b"1234.1234.1234");
    }

    #[test]
    fn segments_must_agree() {
        let mut hint = CallerVersion::default();
        for _ in 0..2 {
            assert!(hint.observe(b"libcuda.so.610.43.03"));
            assert_eq!(hint.bytes(), b"610.43.03");
        }
        assert!(!hint.observe(b"libcuda.so.580.01"));
        assert!(hint.bytes().is_empty());
    }
}
