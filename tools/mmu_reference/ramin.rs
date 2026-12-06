// SPDX-License-Identifier: MIT

struct Field {
    mask: u32,
    shift: u32,
}

impl Field {
    fn pack(&self, value: u32) -> u32 {
        (value & self.mask) << self.shift
    }
}

struct Layout {
    target: Field,
    volatile: Field,
    address_low: Field,
    address_high: Field,
    low_offset: u32,
    high_offset: u32,
    replay: [u32; 2],
    format: [u32; 2],
    page_size: [u32; 2],
}

fn page_directory(
    address: u64,
    aperture: u32,
    volatile: u32,
    replay: usize,
    new_format: usize,
    page_64k: usize,
    target: u32,
) -> [u32; 4] {
    let (layout, format, page_size) = match target {
        u32::MAX => (&BASE, new_format, page_64k),
        0 => (&FIRST_SUBCONTEXT, 1, 1),
        63 => (&LAST_SUBCONTEXT, 1, 1),
        _ => unreachable!(),
    };
    let low = layout.target.pack(aperture)
        | layout.volatile.pack(volatile)
        | layout
            .address_low
            .pack((address >> NV_RS_ABI_RAMIN_BASE_SHIFT) as u32)
        | layout.replay[replay]
        | layout.format[format]
        | layout.page_size[page_size];
    let high = layout.address_high.pack((address >> 32) as u32);
    [layout.low_offset, low, layout.high_offset, high]
}

fn main() {
    for address in [0, 0x12345000, 0x12345678000, 0xfffffffffffff000] {
        for aperture in [0, 2, 3] {
            for volatile in 0..2 {
                for replay in 0..2 {
                    for format in 0..2 {
                        for page_size in 0..2 {
                            for target in [u32::MAX, 0, 63] {
                                let [lo, lv, hi, hv] = page_directory(
                                    address, aperture, volatile, replay, format, page_size, target,
                                );
                                println!("{address} {aperture} {volatile} {replay} {format} {page_size} {target} {lo} {lv} {hi} {hv}");
                            }
                        }
                    }
                }
            }
        }
    }
}
