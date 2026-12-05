// SPDX-License-Identifier: MIT

//! Host ROM image, PCI read trace, and fallible CPU backing allocation.

use std::{
    alloc::{alloc_zeroed, dealloc, Layout},
    collections::HashMap,
    ffi::c_void,
    ptr::{self, NonNull},
    sync::{LazyLock, Mutex},
};

const ROM_BASE: u64 = 0x300000;
const IMAGE_BYTES: usize = if cfg!(nv_rs_mock_rom_sources) {
    0x80000
} else {
    4096
};

#[derive(Clone, Copy, Default)]
enum Image {
    #[default]
    Pattern,
    Valid,
    Transform,
}

struct State {
    buffers: HashMap<usize, Layout>,
    reads: u32,
    fail_read: u32,
    fail_alloc: bool,
    image_kind: Image,
    image: Vec<u8>,
    source_value: u32,
    source_error: bool,
    source_reads: u32,
    allocation_calls: u32,
    last_allocation: usize,
    prom: bool,
}

static ROM: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        buffers: HashMap::new(),
        reads: 0,
        fail_read: 0,
        fail_alloc: false,
        image_kind: Image::Pattern,
        image: vec![0; IMAGE_BYTES],
        source_value: 0,
        source_error: false,
        source_reads: 0,
        allocation_calls: 0,
        last_allocation: 0,
        prom: false,
    })
});

unsafe extern "C" {
    fn fixture_pci_is_removed(pci: *const c_void) -> bool;
    #[cfg(nv_rs_mock_rom_sources)]
    fn fixture_fifo_read(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
}

pub(super) fn alloc(layout: Layout) -> Option<NonNull<u8>> {
    let mut state = ROM.lock().unwrap();
    state.allocation_calls = state.allocation_calls.wrapping_add(1);
    state.last_allocation = layout.size();
    if state.fail_alloc {
        return None;
    }
    let pointer = NonNull::new(unsafe { alloc_zeroed(layout) })?;
    assert!(state
        .buffers
        .insert(pointer.as_ptr().addr(), layout)
        .is_none());
    Some(pointer)
}

pub(super) unsafe fn free(pointer: *mut c_void) {
    if !pointer.is_null() {
        let layout = ROM.lock().unwrap().buffers.remove(&pointer.addr()).unwrap();
        unsafe { dealloc(pointer.cast(), layout) };
    }
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_reset(fail_read: u32, fail_alloc: u32) {
    let mut state = ROM.lock().unwrap();
    assert!(state.buffers.is_empty());
    state.reads = 0;
    state.fail_read = fail_read;
    state.fail_alloc = fail_alloc != 0;
    state.image_kind = Image::Pattern;
}

fn word_at(image: &mut [u8], offset: usize, value: u32) {
    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes
        .iter()
        .fold(0_u8, |sum, byte| sum.wrapping_add(*byte))
        .wrapping_neg()
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_valid_image() {
    let mut state = ROM.lock().unwrap();
    let image = &mut state.image;
    image.fill(0);
    image[..2].copy_from_slice(&[0x55, 0xaa]);
    image[0x18] = 0x40;
    word_at(image, 0x40, 0x52494350);
    word_at(image, 0x44, 0x1db510de);
    image[0x4f] = 3;
    image[0x50] = 1;
    image[0x55] = 0x80;
    image[0x80..0x85].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T']);
    image[0x88..0x8b].copy_from_slice(&[12, 8, 2]);
    image[0x8b] = checksum(&image[0x80..0x8b]);
    image[0x8c..0x8f].copy_from_slice(&[b'B', 1, 22]);
    word_at(image, 0x90, 0x100);
    image[0x94..0x97].copy_from_slice(&[b'i', 1, 11]);
    word_at(image, 0x98, 0x180);
    word_at(image, 0x100, 0x12340001);
    word_at(image, 0x180, 0x12340002);
    image[0x1a0..0x1a4].copy_from_slice(&[0x40, 23, 5, 8]);
    word_at(image, 0x1a6, 0x4edcbdcb);
    image[0x36..0x38].copy_from_slice(&[0xa0, 1]);
    image[511] = checksum(&image[..511]);
    state.image_kind = Image::Valid;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_transform_image() {
    let mut state = ROM.lock().unwrap();
    let image = &mut state.image;
    for (i, byte) in image.iter_mut().enumerate() {
        *byte = (i * 5 + 17) as u8;
    }
    image[2] = 3;
    image[0x18..0x1a].copy_from_slice(&[0x40, 0]);
    word_at(image, 0x40, 0x52494350);
    image[0x50..0x52].copy_from_slice(&[3, 0]);
    image[128..140].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T', 0, 0, 0, 12, 8, 1, 0]);
    image[140..144].copy_from_slice(&[b'B', 2, 28, 0]);
    word_at(image, 144, 256);
    image[282..284].copy_from_slice(&[0, 4]);
    image[1024..1040].fill(0);
    let table = &mut image[1040..];
    table[..6].copy_from_slice(&[1, 13, 0, 1, 3, 0]);
    table[6..20].fill(0);
    word_at(table, 10, 5);
    table[14] = 2;
    table[20..25].copy_from_slice(&[32, 3, 0xde, 0xad, 0xbe]);
    state.image_kind = Image::Transform;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_buffers() -> u32 {
    ROM.lock().unwrap().buffers.len() as u32
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_reads() -> u32 {
    ROM.lock().unwrap().reads
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_source(value: u32, error: u32) {
    let mut state = ROM.lock().unwrap();
    state.source_value = value;
    state.source_error = error != 0;
    state.source_reads = 0;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_source_reads() -> u32 {
    ROM.lock().unwrap().source_reads
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_prom_mode(enabled: u32) {
    ROM.lock().unwrap().prom = enabled != 0;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_nvgi() {
    let mut state = ROM.lock().unwrap();
    let image = &mut state.image;
    image.copy_within(..512, 16);
    image[..16].fill(0);
    word_at(image, 0, 0x4947564e);
    word_at(image, 4, 0x80100);
    word_at(image, 12, 16);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_allocation_calls() -> u32 {
    ROM.lock().unwrap().allocation_calls
}

#[unsafe(no_mangle)]
extern "C" fn fixture_rom_allocation_bounds() -> u32 {
    let before = {
        let mut state = ROM.lock().unwrap();
        assert!(state.buffers.is_empty());
        state.fail_alloc = true;
        state.allocation_calls
    };
    assert!(super::nv_rs_rom_buffer_alloc(u32::MAX as usize).is_null());
    {
        let state = ROM.lock().unwrap();
        assert_eq!(
            (state.allocation_calls, state.last_allocation),
            (before + 1, u32::MAX as usize)
        );
    }
    #[cfg(target_pointer_width = "64")]
    assert!(super::nv_rs_rom_buffer_alloc(0x1_0000_0000).is_null());
    assert!(super::nv_rs_rom_buffer_alloc(0).is_null());
    let mut state = ROM.lock().unwrap();
    assert_eq!(state.allocation_calls, before + 1);
    state.fail_alloc = false;
    3
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_rom_copy_image(offset: u32, length: u32, output: *mut u8) {
    let state = ROM.lock().unwrap();
    let offset = offset as usize;
    let length = length as usize;
    let bytes = &state.image[offset..offset + length];
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), output, bytes.len()) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    #[cfg(nv_rs_mock_rom_sources)]
    {
        let result = unsafe { fixture_fifo_read(pci, offset, value) };
        if result != -38 {
            return result;
        }
    }
    let mut state = ROM.lock().unwrap();
    if cfg!(nv_rs_mock_rom_sources) && offset == 0x1580 {
        state.source_reads = state.source_reads.wrapping_add(1);
        if unsafe { fixture_pci_is_removed(pci) } {
            return -19;
        }
        if state.source_error {
            return -5;
        }
        unsafe { value.write(state.source_value) };
        return 0;
    }

    state.reads = state.reads.wrapping_add(1);
    if unsafe { fixture_pci_is_removed(pci) } {
        return -19;
    }
    if state.reads == state.fail_read {
        return -5;
    }
    let word = if state.prom {
        assert!((ROM_BASE..=0x37fffc).contains(&offset) && offset & 3 == 0);
        let index = (offset - ROM_BASE) as usize;
        u32::from_le_bytes(state.image[index..index + 4].try_into().unwrap())
    } else {
        assert_eq!(offset, ROM_BASE + 4 * u64::from(state.reads - 1));
        let length = match state.image_kind {
            Image::Pattern => 0,
            Image::Valid => 512,
            Image::Transform => 4096,
        };
        if length == 0 {
            offset as u32 ^ 0x12345678
        } else {
            let index = (offset - ROM_BASE) as usize;
            assert!(index + 4 <= length);
            u32::from_le_bytes(state.image[index..index + 4].try_into().unwrap())
        }
    };
    unsafe { value.write(word) };
    0
}
