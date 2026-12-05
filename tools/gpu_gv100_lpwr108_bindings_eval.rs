//! Transcription of the inferred _nv005862rm selector for Lpwr child slot +0x108.
//! Numeric function identities stand in for addresses in the original fixture.

fn slot_108(chip: u16) -> u16 {
    let index = chip & 0x1f;
    let bit = 1u32 << index;
    match chip >> 5 {
        1 if index == 0x1c => 19294,
        1 if bit & 0x60000000 != 0 => 19290,
        1 if bit & 0x0008f800 != 0 => 19289,
        1 if bit & 0x09f00000 != 0 => 19288,
        1 if index == 0x1f => 19291,
        2 if bit & 0x6 != 0 => 19292,
        2 if bit & 0x3e0 != 0 => 19293,
        2 if bit & 0xc00 != 0 => 19291,
        _ => 19295,
    }
}

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--sweep")
    {
        for chip in 0..=u16::MAX {
            for rm in 0..3 {
                println!("{chip:04x} {rm} {}", slot_108(chip));
            }
        }
        return;
    }
    for chip in [0x23, 0x34, 0x3d, 0x3c] {
        for rm in 0..3 {
            println!("chip{chip:02x} RM{rm} +108=_nv{:06}rm", slot_108(chip));
        }
    }
}
