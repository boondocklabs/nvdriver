// SPDX-License-Identifier: MIT
//! A PSF2 font expanded once into an opaque XRGB8888 atlas.

use std::collections::BTreeMap;

const PSF2_MAGIC: u32 = 0x864a_b572;
const HAS_UNICODE_TABLE: u32 = 1;
const ATLAS_COLUMNS: usize = 16;

pub struct GlyphAtlas {
    pub width: usize,
    pub height: usize,
    pub glyph_width: usize,
    pub glyph_height: usize,
    pub pixels: Vec<u32>,
    aliases: Option<BTreeMap<char, usize>>,
    glyph_count: usize,
    background: u32,
}

#[derive(Clone, Copy)]
pub struct GlyphBlit {
    pub source: [usize; 2],
    pub destination: [usize; 2],
}

impl GlyphAtlas {
    pub fn parse(bytes: &[u8], foreground: u32, background: u32) -> Result<Self, String> {
        fn field(bytes: &[u8], index: usize) -> Result<u32, String> {
            let offset = index * 4;
            let value = bytes
                .get(offset..offset + 4)
                .ok_or("truncated PSF2 header")?;
            Ok(u32::from_le_bytes(value.try_into().unwrap()))
        }

        if field(bytes, 0)? != PSF2_MAGIC || field(bytes, 1)? != 0 {
            return Err("expected a version-zero PSF2 font".into());
        }
        let offset = field(bytes, 2)? as usize;
        let flags = field(bytes, 3)?;
        let glyph_count = field(bytes, 4)? as usize;
        let bytes_per_glyph = field(bytes, 5)? as usize;
        let glyph_height = field(bytes, 6)? as usize;
        let glyph_width = field(bytes, 7)? as usize;
        let bitmap_pitch = glyph_width.div_ceil(8);
        if offset < 32
            || flags & !HAS_UNICODE_TABLE != 0
            || !(1..=4096).contains(&glyph_count)
            || !(1..=64).contains(&glyph_width)
            || !(1..=64).contains(&glyph_height)
            || bytes_per_glyph != bitmap_pitch * glyph_height
        {
            return Err("unsupported PSF2 header or glyph dimensions".into());
        }
        let end = offset
            .checked_add(glyph_count * bytes_per_glyph)
            .ok_or("PSF2 font length overflow")?;
        let bitmap = bytes.get(offset..end).ok_or("truncated PSF2 bitmap data")?;
        let aliases = if flags & HAS_UNICODE_TABLE != 0 {
            Some(parse_aliases(&bytes[end..], glyph_count)?)
        } else {
            None
        };
        let width = glyph_width * ATLAS_COLUMNS;
        let height = glyph_height * glyph_count.div_ceil(ATLAS_COLUMNS);
        let foreground = foreground & 0x00ff_ffff;
        let background = background & 0x00ff_ffff;
        let mut pixels = vec![background; width * height];

        for (glyph, bitmap) in bitmap.chunks_exact(bytes_per_glyph).enumerate() {
            let x = glyph % ATLAS_COLUMNS * glyph_width;
            let y = glyph / ATLAS_COLUMNS * glyph_height;
            for (row, bits) in bitmap.chunks_exact(bitmap_pitch).enumerate() {
                for column in 0..glyph_width {
                    if bits[column / 8] & (0x80 >> (column % 8)) != 0 {
                        pixels[(y + row) * width + x + column] = foreground;
                    }
                }
            }
        }
        Ok(Self {
            width,
            height,
            glyph_width,
            glyph_height,
            pixels,
            aliases,
            glyph_count,
            background,
        })
    }

    /// Lay out cells at `origin`, preserving whole glyph rectangles at the frame edges.
    pub fn layout(&self, text: &str, frame: [usize; 2], origin: [usize; 2]) -> Vec<GlyphBlit> {
        let columns = frame[0].saturating_sub(origin[0]) / self.glyph_width;
        let rows = frame[1].saturating_sub(origin[1]) / self.glyph_height;
        if columns == 0 || rows == 0 {
            return Vec::new();
        }
        let (mut x, mut y) = (0, 0);
        let mut blits = Vec::new();
        for ch in text.chars() {
            if y >= rows {
                break;
            }
            if ch == '\n' {
                x = 0;
                y += 1;
                continue;
            }
            if ch == '\t' {
                x = ((x / 4 + 1) * 4).min(columns);
                continue;
            }
            if ch.is_control() {
                continue;
            }
            if x >= columns {
                x = 0;
                y += 1;
            }
            if y >= rows {
                break;
            }
            if let Some(glyph) = self.glyph(ch).or_else(|| self.glyph('?')) {
                blits.push(GlyphBlit {
                    source: [
                        glyph % ATLAS_COLUMNS * self.glyph_width,
                        glyph / ATLAS_COLUMNS * self.glyph_height,
                    ],
                    destination: [
                        origin[0] + x * self.glyph_width,
                        origin[1] + y * self.glyph_height,
                    ],
                });
            }
            x += 1;
        }
        blits
    }

    pub fn background(&self) -> u32 {
        self.background
    }

    fn glyph(&self, ch: char) -> Option<usize> {
        if let Some(aliases) = &self.aliases {
            return aliases.get(&ch).copied();
        }
        let index = ch as usize;
        (index < self.glyph_count).then_some(index)
    }
}

fn parse_aliases(mut table: &[u8], glyph_count: usize) -> Result<BTreeMap<char, usize>, String> {
    let mut aliases = BTreeMap::new();
    for glyph in 0..glyph_count {
        let end = table
            .iter()
            .position(|&b| b == 0xff)
            .ok_or("truncated PSF2 Unicode table")?;
        let entry = &table[..end];
        // Only the part before the first sequence marker consists of individual aliases.
        let end_of_aliases = entry.iter().position(|&b| b == 0xfe).unwrap_or(entry.len());
        for ch in std::str::from_utf8(&entry[..end_of_aliases])
            .map_err(|_| "invalid PSF2 Unicode alias")?
            .chars()
        {
            aliases.entry(ch).or_insert(glyph);
        }
        table = &table[end + 1..];
    }
    Ok(aliases)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Vec<u8> {
        let mut bytes: Vec<u8> = [PSF2_MAGIC, 0, 32, 1, 2, 4, 2, 9]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        bytes.extend([0x80, 0x80, 0, 0, 0x40, 0, 0, 0]);
        bytes.extend(b"A\xfeAZ\xff?\xff");
        bytes
    }

    #[test]
    fn expands_msb_first_rows_and_uses_unicode_slots() {
        let atlas = GlyphAtlas::parse(&font(), 0xff, 0x12).unwrap();
        assert_eq!(atlas.height, 2);
        assert_eq!(
            [atlas.pixels[0], atlas.pixels[8], atlas.pixels[atlas.width]],
            [0xff, 0xff, atlas.background()]
        );
        let blits = atlas.layout("AZ\nA", [22, 6], [2, 1]);
        assert_eq!(blits.len(), 3);
        assert_eq!([blits[0].source, blits[1].source], [[0, 0], [9, 0]]);
        assert_eq!(blits[2].destination, [2, 3]);
    }

    #[test]
    fn rejects_truncated_font_data() {
        let mut bytes = font();
        bytes.pop();
        assert!(GlyphAtlas::parse(&bytes, 1, 0).is_err());
        assert!(GlyphAtlas::parse(&bytes[..34], 1, 0).is_err());
    }
}
