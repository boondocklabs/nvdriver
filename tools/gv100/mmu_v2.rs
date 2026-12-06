fn pde(phys: u64, video: bool) -> u64 {
    let (aperture, mask) = if video {
        (NV_MMU_VER2_PDE_APERTURE_VIDEO_MEMORY, 0x01ff_ffff)
    } else {
        (
            NV_MMU_VER2_PDE_APERTURE_SYSTEM_COHERENT_MEMORY,
            0x003f_ffff_ffff_ffff,
        )
    };
    let addr = (phys >> NV_MMU_VER2_PDE_ADDRESS_SHIFT) & mask;
    NV_MMU_VER2_PDE_IS_PDE_TRUE | (aperture << 1) | (NV_MMU_VER2_PDE_VOL_TRUE << 3) | (addr << 8)
}

enum Protection {
    ReadOnly,
    ReadWrite,
    ReadWriteAtomic,
}

fn pte(phys: u64, video: bool, protection: Protection, cached: bool) -> u64 {
    let (aperture, mask) = if video {
        (NV_MMU_VER2_PTE_APERTURE_VIDEO_MEMORY, 0x01ff_ffff)
    } else {
        (
            NV_MMU_VER2_PTE_APERTURE_SYSTEM_COHERENT_MEMORY,
            0x003f_ffff_ffff_ffff,
        )
    };
    let volatile = if cached {
        NV_MMU_VER2_PTE_VOL_FALSE
    } else {
        NV_MMU_VER2_PTE_VOL_TRUE
    };
    let read_only = match protection {
        Protection::ReadOnly => NV_MMU_VER2_PTE_READ_ONLY_TRUE,
        _ => NV_MMU_VER2_PTE_READ_ONLY_FALSE,
    };
    let atomic_disabled = match protection {
        Protection::ReadWriteAtomic => NV_MMU_VER2_PTE_ATOMIC_DISABLE_FALSE,
        _ => NV_MMU_VER2_PTE_ATOMIC_DISABLE_TRUE,
    };
    let addr = (phys >> NV_MMU_VER2_PTE_ADDRESS_SHIFT) & mask;
    NV_MMU_VER2_PTE_VALID_TRUE
        | (aperture << 1)
        | (volatile << 3)
        | (read_only << 6)
        | (atomic_disabled << 7)
        | (addr << 8)
        | (NV_MMU_PTE_KIND_PITCH << 56)
}

fn main() {
    let sked = NV_MMU_VER2_PTE_VALID_TRUE | (NV_MMU_PTE_KIND_SMSKED_MESSAGE << 56);
    println!("sked {sked:#018x}");
    println!("pde_sys {:#018x}", pde(0x200001000, false));
    println!("pde_vid {:#018x}", pde(0x7ffe0000, true));
    println!(
        "pte_sys_rwa_uc {:#018x}",
        pte(0x123456000, false, Protection::ReadWriteAtomic, false)
    );
    println!(
        "pte_sys_rw_c {:#018x}",
        pte(0x123456000, false, Protection::ReadWrite, true)
    );
    println!(
        "pte_vid_ro_c {:#018x}",
        pte(0x7fdf0000, true, Protection::ReadOnly, true)
    );
    println!(
        "pte_vid_rwa_c {:#018x}",
        pte(0x7fdf0000, true, Protection::ReadWriteAtomic, true)
    );
}
