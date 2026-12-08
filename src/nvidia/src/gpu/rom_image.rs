//! Map VBIOS BIT offsets across an intervening UEFI PCI expansion image.
//!
//! BIT pointers address a logical legacy image followed by NVIDIA board data.
//! When a UEFI image is inserted between them, physical PROM offsets above
//! the legacy image include the UEFI image length. Parsers which take a plain
//! byte slice can use `compact_uefi_in_place` before following BIT pointers.

use nv_rs_abi::NvStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Layout {
    pub legacy_bytes: usize,
    pub uefi_bytes: usize,
    pub logical_bytes: usize,
}

fn invalid() -> NvStatus {
    NvStatus::INVALID_ARGUMENT
}

fn image(rom: &[u8], offset: usize) -> Result<(usize, u8, bool), NvStatus> {
    let header = rom
        .get(offset..offset.checked_add(0x1a).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if header[..2] != [0x55, 0xaa] {
        return Err(invalid());
    }
    let pcir = offset
        .checked_add(usize::from(u16::from_le_bytes([
            header[0x18],
            header[0x19],
        ])))
        .ok_or_else(invalid)?;
    let record = rom
        .get(pcir..pcir.checked_add(0x16).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if record[..4] != *b"PCIR" {
        return Err(invalid());
    }
    let bytes = usize::from(u16::from_le_bytes([record[0x10], record[0x11]]))
        .checked_mul(512)
        .ok_or_else(invalid)?;
    if bytes == 0 || offset.checked_add(bytes).is_none_or(|end| end > rom.len()) {
        return Err(invalid());
    }
    if pcir + 0x16 > offset + bytes {
        return Err(invalid());
    }
    Ok((bytes, record[0x14], record[0x15] & 0x80 != 0))
}

/// Remove the UEFI image(s) from a mutable PROM snapshot so existing BIT
/// parsers see the address space encoded in the legacy image. The caller must
/// capture the board-data tail after the last PCI image as well.
pub fn compact_uefi_in_place(rom: &mut [u8]) -> Result<Layout, NvStatus> {
    let (legacy_bytes, code, mut last) = image(rom, 0)?;
    if code != 0 {
        return Err(NvStatus::NOT_SUPPORTED);
    }
    let mut physical = legacy_bytes;
    let mut uefi_bytes = 0usize;
    while !last {
        let (bytes, code, is_last) = image(rom, physical)?;
        if code != 3 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        uefi_bytes = uefi_bytes.checked_add(bytes).ok_or_else(invalid)?;
        physical = physical.checked_add(bytes).ok_or_else(invalid)?;
        last = is_last;
    }
    if uefi_bytes != 0 {
        rom.copy_within(physical.., legacy_bytes);
    }
    Ok(Layout {
        legacy_bytes,
        uefi_bytes,
        logical_bytes: rom.len() - uefi_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_uefi_and_preserves_board_data() {
        let mut rom = [0xff; 1536];
        for (base, code, last) in [(0, 0, false), (512, 3, true)] {
            rom[base..base + 2].copy_from_slice(&[0x55, 0xaa]);
            rom[base + 0x18..base + 0x1a].copy_from_slice(&0x20u16.to_le_bytes());
            rom[base + 0x20..base + 0x24].copy_from_slice(b"PCIR");
            rom[base + 0x30..base + 0x32].copy_from_slice(&1u16.to_le_bytes());
            rom[base + 0x34] = code;
            rom[base + 0x35] = if last { 0x80 } else { 0 };
        }
        rom[1024..1028].copy_from_slice(b"data");
        let layout = compact_uefi_in_place(&mut rom).unwrap();
        assert_eq!(
            layout,
            Layout {
                legacy_bytes: 512,
                uefi_bytes: 512,
                logical_bytes: 1024
            }
        );
        assert_eq!(&rom[512..516], b"data");
    }

    #[test]
    fn malformed_chain_never_moves_bytes() {
        let mut rom = [0; 1024];
        let before = rom;
        assert_eq!(
            compact_uefi_in_place(&mut rom),
            Err(NvStatus::INVALID_ARGUMENT)
        );
        assert_eq!(rom, before);
    }
}
