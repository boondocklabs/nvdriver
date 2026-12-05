// SPDX-License-Identifier: MIT

//! Hardware-format oracle from the pinned Volta and GP100/GV100 headers.

#![no_std]

mod hw {
    include!(env!("NV_RS_PAGE_TABLE_ORACLE_FIELDS"));
}

struct Field {
    low: u32,
    width: u32,
}

impl Field {
    const fn mask(&self) -> u64 {
        u64::MAX >> (64 - self.width)
    }

    const fn pack(&self, value: u64) -> u64 {
        (value & self.mask()) << (self.low % 64)
    }

    const fn pack_word(&self, value: u64) -> u64 {
        (value & self.mask()) << (self.low % 32)
    }
}

#[unsafe(no_mangle)]
extern "C" fn fixture_volta_sys_pde(address: u64, depth: u32, ats: u32) -> u64 {
    let mut bits = hw::NV_MMU_VER2_PDE_IS_PDE.pack(hw::NV_MMU_VER2_PDE_IS_PDE_TRUE)
        | hw::NV_MMU_VER2_PDE_VOL.pack(hw::NV_MMU_VER2_PDE_VOL_TRUE)
        | hw::NV_MMU_VER2_PDE_APERTURE.pack(hw::NV_MMU_VER2_PDE_APERTURE_SYSTEM_COHERENT_MEMORY)
        | hw::NV_MMU_VER2_PDE_ADDRESS_SYS.pack(address >> hw::NV_MMU_VER2_PDE_ADDRESS_SHIFT);
    if ats != 0 && depth == 2 {
        bits |= hw::NV_MMU_VER2_PDE_NO_ATS.pack(hw::NV_MMU_VER2_PDE_NO_ATS_TRUE);
    }
    bits
}

#[unsafe(no_mangle)]
extern "C" fn fixture_volta_small_sys_pde(address: u64) -> u64 {
    hw::NV_MMU_VER2_DUAL_PDE_VOL_SMALL.pack(hw::NV_MMU_VER2_DUAL_PDE_VOL_SMALL_TRUE)
        | hw::NV_MMU_VER2_DUAL_PDE_APERTURE_SMALL
            .pack(hw::NV_MMU_VER2_DUAL_PDE_APERTURE_SMALL_SYSTEM_COHERENT_MEMORY)
        | hw::NV_MMU_VER2_DUAL_PDE_ADDRESS_SMALL_SYS
            .pack(address >> hw::NV_MMU_VER2_DUAL_PDE_ADDRESS_SHIFT)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_volta_video_pte(address: u64) -> u64 {
    let shifted = address >> hw::NV_MMU_VER2_PTE_ADDRESS_SHIFT;
    hw::NV_MMU_VER2_PTE_VALID.pack(hw::NV_MMU_VER2_PTE_VALID_TRUE)
        | hw::NV_MMU_VER2_PTE_APERTURE.pack(hw::NV_MMU_VER2_PTE_APERTURE_VIDEO_MEMORY)
        | hw::NV_MMU_VER2_PTE_ADDRESS_VID.pack(shifted)
        | hw::NV_MMU_VER2_PTE_COMPTAGLINE.pack(shifted >> hw::NV_MMU_VER2_PTE_ADDRESS_VID.width)
        | hw::NV_MMU_VER2_PTE_KIND.pack(hw::NV_MMU_PTE_KIND_PITCH)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_ramin_base_low(address: u64) -> u64 {
    hw::NV_RAMIN_PAGE_DIR_BASE_LO.pack_word(address >> 12)
        | hw::NV_RAMIN_PAGE_DIR_BASE_TARGET
            .pack_word(hw::NV_RAMIN_PAGE_DIR_BASE_TARGET_SYS_MEM_COHERENT)
        | hw::NV_RAMIN_USE_NEW_PT_FORMAT.pack_word(1)
        | hw::NV_RAMIN_BIG_PAGE_SIZE.pack_word(1)
        | hw::NV_RAMIN_PAGE_DIR_BASE_FAULT_REPLAY_TEX.pack_word(1)
        | hw::NV_RAMIN_PAGE_DIR_BASE_FAULT_REPLAY_GCC.pack_word(1)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_ramin_base_high(address: u64) -> u64 {
    hw::NV_RAMIN_PAGE_DIR_BASE_HI.pack_word(address >> 32)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_volta_fault_sys_pte(address: u64) -> u64 {
    hw::NV_MMU_VER2_PTE_VALID.pack(hw::NV_MMU_VER2_PTE_VALID_TRUE)
        | hw::NV_MMU_VER2_PTE_VOL.pack(hw::NV_MMU_VER2_PTE_VOL_TRUE)
        | hw::NV_MMU_VER2_PTE_APERTURE.pack(hw::NV_MMU_VER2_PTE_APERTURE_SYSTEM_COHERENT_MEMORY)
        | hw::NV_MMU_VER2_PTE_ADDRESS_SYS.pack(address >> hw::NV_MMU_VER2_PTE_ADDRESS_SHIFT)
        | hw::NV_MMU_VER2_PTE_KIND.pack(hw::NV_MMU_PTE_KIND_PITCH)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_bar2_instance_low(address: u64, big64: u32, volatile_root: u32) -> u64 {
    hw::NV_RAMIN_PAGE_DIR_BASE_LO.pack_word(address >> 12)
        | hw::NV_RAMIN_PAGE_DIR_BASE_TARGET
            .pack_word(hw::NV_RAMIN_PAGE_DIR_BASE_TARGET_SYS_MEM_COHERENT)
        | hw::NV_RAMIN_PAGE_DIR_BASE_VOL.pack_word(u64::from(volatile_root))
        | hw::NV_RAMIN_USE_NEW_PT_FORMAT.pack_word(1)
        | hw::NV_RAMIN_BIG_PAGE_SIZE.pack_word(u64::from(big64))
}

#[unsafe(no_mangle)]
extern "C" fn fixture_volta_sparse_pte() -> u64 {
    hw::NV_MMU_VER2_PTE_VOL.pack(hw::NV_MMU_VER2_PTE_VOL_TRUE)
}

// Pinned Linux 5.15 GP100/GV100 join layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_small_vm_instance(root: u64, limit: u64, bytes: *mut u8) {
    let low = fixture_bar2_instance_low(root, 1, 1) as u32;
    let high = (root >> 32) as u32;
    let last = limit.wrapping_sub(1);
    unsafe { bytes.write_bytes(0, 0x1000) };
    let store = |offset, value: u32| unsafe {
        bytes
            .add(offset)
            .cast::<u32>()
            .write_unaligned(value.to_le());
    };
    store(0x200, low);
    store(0x204, high);
    store(0x208, last as u32);
    store(0x20c, (last >> 32) as u32);
    store(0x2a0, low);
    store(0x2a4, high);
    for index in 1..64 {
        store(0x2a0 + index * 0x10, 1);
        store(0x2a4 + index * 0x10, 1);
    }
    store(0x298, 1);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_small_vm_pte(address: u64, readonly: u32) -> u64 {
    hw::NV_MMU_VER2_PTE_VALID.pack(hw::NV_MMU_VER2_PTE_VALID_TRUE)
        | hw::NV_MMU_VER2_PTE_APERTURE.pack(hw::NV_MMU_VER2_PTE_APERTURE_SYSTEM_COHERENT_MEMORY)
        | hw::NV_MMU_VER2_PTE_ADDRESS_SYS.pack(address >> hw::NV_MMU_VER2_PTE_ADDRESS_SHIFT)
        | hw::NV_MMU_VER2_PTE_READ_ONLY.pack(u64::from(readonly))
        | hw::NV_MMU_VER2_PTE_ATOMIC_DISABLE.pack(hw::NV_MMU_VER2_PTE_ATOMIC_DISABLE_TRUE)
}
