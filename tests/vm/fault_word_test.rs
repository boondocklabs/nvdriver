// SPDX-License-Identifier: MIT

//! Exercise coherent DMA word access with a packet produced by QEMU EDU.

use core::{ffi::c_void, mem, ptr};

use super::{
    bindings, nv_rs_dma_allocate, nv_rs_dma_context_close, nv_rs_dma_context_create, nv_rs_dma_map,
    nv_rs_dma_read, nv_rs_dma_read_word, nv_rs_dma_release, nv_rs_dma_sync_cpu,
    nv_rs_dma_sync_device, nv_rs_dma_unmap, nv_rs_dma_write, nv_rs_dma_write_word, Backing,
    Mapping,
};

unsafe extern "C" {
    fn nv_rs_pci_bus_master(pci: *mut c_void, enable: bool) -> i32;
    fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
}

fn ticks() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::jiffies) }
}

#[no_mangle]
unsafe extern "C" fn vm_edu_copy(
    pci: *mut c_void,
    source: u64,
    destination: u64,
    size: u32,
    command: u32,
) {
    let deadline = ticks().wrapping_add(3 * bindings::CONFIG_HZ as usize);
    const DMA_COMMAND: u64 = 0x98;
    const DMA_RUNNING: u32 = 1;
    let registers = [
        (0x80, source as u32),
        (0x84, (source >> 32) as u32),
        (0x88, destination as u32),
        (0x8c, (destination >> 32) as u32),
        (0x90, size),
        (0x94, 0),
        (DMA_COMMAND, command),
    ];
    for (offset, value) in registers {
        assert_eq!(unsafe { nv_rs_pci_write32(pci, offset, value) }, 0);
    }
    loop {
        let mut status = 0;
        assert_eq!(
            unsafe { nv_rs_pci_read32(pci, DMA_COMMAND, &mut status) },
            0
        );
        if status & DMA_RUNNING == 0 {
            return;
        }
        unsafe { bindings::msleep(1) };
        // Match Linux time_before across wrap. The caller owns backing until
        // DMA has quiesced, so timeout aborts the guest instead of releasing it.
        assert!(
            (ticks().wrapping_sub(deadline) as isize) < 0,
            "EDU DMA did not quiesce"
        );
    }
}

#[repr(C)]
pub(super) struct Owner {
    context: *mut c_void,
    backing: Backing,
    mapping: Mapping,
    pub(super) checks: u32,
}

const _: () = assert!(mem::offset_of!(Owner, checks) == 72 && mem::size_of::<Owner>() == 80);

macro_rules! check {
    ($owner:ident, $condition:expr) => {
        assert!($condition);
        $owner.checks += 1;
    };
}

#[no_mangle]
pub(super) unsafe extern "C" fn vm_fault_words_test(pci: *mut c_void, owner: *mut Owner) -> i32 {
    const PAGE: u64 = 4096;
    const PACKET_BYTES: u64 = 32;
    const SRAM: u64 = 0x40000;
    const SOURCE: u64 = 64;
    const PACKET: u64 = 256;
    const VALID: u64 = PACKET + 28;
    const READBACK: u64 = 512;
    const EINVAL: i32 = -(bindings::EINVAL as i32);

    unsafe {
        owner.write_bytes(0, 1);
        let owner = &mut *owner;
        check!(
            owner,
            nv_rs_dma_context_create(pci, 32, &mut owner.context) == 0
        );
        let context = owner.context;
        check!(
            owner,
            nv_rs_dma_allocate(context, PAGE, PAGE, &mut owner.backing) == 0
        );
        check!(
            owner,
            nv_rs_dma_map(context, &owner.backing, &mut owner.mapping) == 0
        );
        let backing = &raw const owner.backing;
        let mapping = &raw const owner.mapping;
        let mut value = 0xdead_beef;
        let invalid = Mapping {
            token: owner.mapping.token + 1,
            ..owner.mapping
        };
        for offset in [1, PAGE, u64::MAX - 3] {
            check!(
                owner,
                nv_rs_dma_read_word(context, backing, mapping, offset, &mut value) == EINVAL
            );
            if offset == 1 {
                assert_eq!(value, 0xdead_beef);
            }
            check!(
                owner,
                nv_rs_dma_write_word(context, backing, mapping, offset, 0) == EINVAL
            );
        }
        check!(
            owner,
            nv_rs_dma_read_word(context, backing, &invalid, 0, &mut value) == EINVAL
        );
        check!(
            owner,
            nv_rs_dma_write_word(context, backing, &invalid, 0, 0) == EINVAL
        );
        check!(
            owner,
            nv_rs_dma_read_word(context, backing, mapping, VALID, &mut value) == 0 && value == 0
        );

        let mut packet =
            core::array::from_fn::<_, 8, _>(|index| (0x1020_3040 + index as u32).to_le());
        packet[7] = 0x8000_0007u32.to_le();
        check!(
            owner,
            nv_rs_dma_write(
                context,
                backing,
                SOURCE,
                packet.as_ptr().cast(),
                PACKET_BYTES
            ) == 0
        );
        check!(
            owner,
            nv_rs_dma_sync_device(context, backing, mapping, SOURCE, PACKET_BYTES) == 0
        );
        check!(owner, nv_rs_pci_bus_master(pci, true) == 0);
        let dma = owner.mapping.address;

        vm_edu_copy(pci, dma + SOURCE, SRAM, 32, 1);
        vm_edu_copy(pci, SRAM, dma + PACKET, 28, 3);
        check!(
            owner,
            nv_rs_dma_sync_cpu(context, backing, mapping, PACKET, PACKET_BYTES) == 0
        );
        check!(
            owner,
            nv_rs_dma_read_word(context, backing, mapping, VALID, &mut value) == 0 && value == 0
        );

        // The device publishes the valid word after the payload DMA completes.
        vm_edu_copy(pci, SRAM + 28, dma + VALID, 4, 3);
        check!(
            owner,
            nv_rs_dma_read_word(context, backing, mapping, VALID, &mut value) == 0
                && value == packet[7]
        );
        check!(
            owner,
            nv_rs_dma_sync_cpu(context, backing, mapping, PACKET, PACKET_BYTES) == 0
        );
        for (index, word) in packet.into_iter().enumerate() {
            let offset = PACKET + 4 * index as u64;
            check!(
                owner,
                nv_rs_dma_read_word(context, backing, mapping, offset, &mut value) == 0
                    && value == word
            );
        }
        for offset in (PACKET..PACKET + PACKET_BYTES).step_by(4) {
            check!(
                owner,
                nv_rs_dma_write_word(context, backing, mapping, offset, 0) == 0
            );
        }
        check!(
            owner,
            nv_rs_dma_sync_device(context, backing, mapping, PACKET, PACKET_BYTES) == 0
        );

        // Device readback must see all 32 bytes cleared.
        vm_edu_copy(pci, dma + PACKET, SRAM, 32, 1);
        vm_edu_copy(pci, SRAM, dma + READBACK, 32, 3);
        check!(
            owner,
            nv_rs_dma_sync_cpu(context, backing, mapping, READBACK, PACKET_BYTES) == 0
        );
        let mut output = [0xffu8; 32];
        check!(
            owner,
            nv_rs_dma_read(
                context,
                backing,
                READBACK,
                output.as_mut_ptr().cast(),
                PACKET_BYTES
            ) == 0
        );
        check!(owner, output == [0; 32]);
        check!(owner, nv_rs_pci_bus_master(pci, false) == 0);
    }
    0
}

#[no_mangle]
pub(super) unsafe extern "C" fn vm_fault_words_removed(owner: *mut Owner) -> i32 {
    const ENODEV: i32 = -(bindings::ENODEV as i32);
    unsafe {
        let owner = &mut *owner;
        let mut value = 0;
        let context = owner.context;
        let backing = &raw const owner.backing;
        let mapping = &raw const owner.mapping;
        check!(
            owner,
            nv_rs_dma_read_word(context, backing, mapping, 0, &mut value) == ENODEV
        );
        check!(
            owner,
            nv_rs_dma_write_word(context, backing, mapping, 0, 0) == ENODEV
        );
        check!(owner, nv_rs_dma_unmap(context, backing, mapping) == 0);
        check!(owner, nv_rs_dma_release(context, backing) == 0);
        check!(owner, nv_rs_dma_context_close(context) == 0);
        owner.context = ptr::null_mut();
    }
    0
}

#[no_mangle]
unsafe extern "C" fn vm_edu_check_firmware_dma(
    pci: *mut c_void,
    source: u64,
    expected: *const u8,
    bytes: u64,
    checks: *mut u32,
) {
    const PAGE: usize = bindings::PAGE_SIZE;
    const SRAM: u64 = 0x40000;
    let mut scratch =
        kernel::alloc::KBox::<[u8; PAGE]>::new_uninit(kernel::alloc::flags::GFP_KERNEL).unwrap();
    let mut context = ptr::null_mut();
    let mut backing = mem::MaybeUninit::<Backing>::uninit();
    let mut mapping = mem::MaybeUninit::<Mapping>::uninit();

    unsafe {
        *checks += 1;
        assert_eq!(nv_rs_dma_context_create(pci, 32, &mut context), 0);
        assert_eq!(
            nv_rs_dma_allocate(context, PAGE as u64, PAGE as u64, backing.as_mut_ptr()),
            0
        );
        assert_eq!(
            nv_rs_dma_map(context, backing.as_ptr(), mapping.as_mut_ptr()),
            0
        );
        assert_eq!(nv_rs_pci_bus_master(pci, true), 0);
        *checks += 4;

        let dma = mapping.assume_init_ref().address;
        let mut offset = 0;
        while offset < bytes {
            // EDU rejects a transfer ending at its last scratch byte.
            let length = (bytes - offset).min((PAGE / 2) as u64);
            let scratch_ptr = scratch.as_mut_ptr().cast::<u8>();
            assert_eq!(
                nv_rs_dma_sync_device(context, backing.as_ptr(), mapping.as_ptr(), 0, length),
                0
            );
            vm_edu_copy(pci, source + offset, SRAM, length as u32, 1);
            vm_edu_copy(pci, SRAM, dma, length as u32, 3);
            assert_eq!(
                nv_rs_dma_sync_cpu(context, backing.as_ptr(), mapping.as_ptr(), 0, length),
                0
            );
            assert_eq!(
                nv_rs_dma_read(context, backing.as_ptr(), 0, scratch_ptr.cast(), length),
                0
            );
            assert_eq!(
                core::slice::from_raw_parts(scratch_ptr, length as usize),
                core::slice::from_raw_parts(expected.add(offset as usize), length as usize)
            );
            *checks += 4;
            offset += length;
        }

        assert_eq!(nv_rs_pci_bus_master(pci, false), 0);
        assert_eq!(
            nv_rs_dma_unmap(context, backing.as_ptr(), mapping.as_ptr()),
            0
        );
        assert_eq!(nv_rs_dma_release(context, backing.as_ptr()), 0);
        assert_eq!(nv_rs_dma_context_close(context), 0);
        *checks += 4;
    }
}
