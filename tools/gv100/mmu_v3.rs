fn pte(aperture: u64, phys: u64, peer_id: u64, pcf: u64) -> u64 {
    let mask = if aperture == 0 {
        0x0fff_ffff
    } else {
        0x00ff_ffff_ffff
    };
    let addr = ((phys >> NV_MMU_VER3_PTE_ADDRESS_SHIFT) & mask) << 12;
    let peer = if aperture == 1 {
        (peer_id & 7) << 61
    } else {
        0
    };
    NV_MMU_VER3_PTE_VALID_TRUE
        | (aperture << 1)
        | (pcf << 3)
        | (NV_MMU_PTE_KIND_GENERIC_MEMORY << 8)
        | addr
        | peer
}

fn main() {
    let sked = NV_MMU_VER3_PTE_VALID_TRUE
        | (NV_MMU_VER3_PTE_APERTURE_SYSTEM_NON_COHERENT_MEMORY << 1)
        | (NV_MMU_VER3_PTE_PCF_REGULAR_RW_ATOMIC_UNCACHED_ACE << 3)
        | (NV_MMU_PTE_KIND_SMSKED_MESSAGE << 8);
    let sparse = NV_MMU_VER3_PTE_PCF_SPARSE << 3;
    let unmapped_64k = NV_MMU_VER3_PTE_PCF_NO_VALID_4KB_PAGE << 3;
    let poison = NV_MMU_VER3_PTE_VALID_TRUE
        | (NV_MMU_VER3_PTE_PCF_PRIVILEGE_RO_NO_ATOMIC_UNCACHED_ACD << 3)
        | (NV_MMU_PTE_KIND_GENERIC_MEMORY << 8)
        | (((0x2bad000000 >> NV_MMU_VER3_PTE_ADDRESS_SHIFT) & 0x0fff_ffff) << 12);
    let pte_sys = pte(
        NV_MMU_VER3_PTE_APERTURE_SYSTEM_COHERENT_MEMORY,
        0x123456000,
        0,
        NV_MMU_VER3_PTE_PCF_REGULAR_RW_ATOMIC_UNCACHED_ACE,
    );
    let pte_peer5 = pte(
        NV_MMU_VER3_PTE_APERTURE_PEER_MEMORY,
        0x80001000,
        5,
        NV_MMU_VER3_PTE_PCF_REGULAR_RW_NO_ATOMIC_CACHED_ACD,
    );
    let pte_vid_ro = pte(
        NV_MMU_VER3_PTE_APERTURE_VIDEO_MEMORY,
        0x7fdf0000,
        0,
        NV_MMU_VER3_PTE_PCF_REGULAR_RO_NO_ATOMIC_CACHED_ACE,
    );
    let pde_vid = (NV_MMU_VER3_PDE_APERTURE_VIDEO_MEMORY << 1)
        | (NV_MMU_VER3_PDE_PCF_VALID_UNCACHED_ATS_ALLOWED << 3)
        | (((0x7ffe0000 >> NV_MMU_VER3_PDE_ADDRESS_SHIFT) & 0x00ff_ffff_ffff) << 12);
    let dual_big = (NV_MMU_VER3_DUAL_PDE_APERTURE_BIG_SYSTEM_COHERENT_MEMORY << 1)
        | (NV_MMU_VER3_DUAL_PDE_PCF_BIG_VALID_UNCACHED_ATS_ALLOWED << 3)
        | (((0x100000100 >> NV_MMU_VER3_DUAL_PDE_ADDRESS_BIG_SHIFT) & 0x0fff_ffff_ffff) << 8);
    let dual_small = (NV_MMU_VER3_DUAL_PDE_APERTURE_SMALL_VIDEO_MEMORY << 1)
        | (NV_MMU_VER3_DUAL_PDE_PCF_SMALL_VALID_UNCACHED_ATS_ALLOWED << 3)
        | (((0x7ffe1000 >> NV_MMU_VER3_DUAL_PDE_ADDRESS_SHIFT) & 0x00ff_ffff_ffff) << 12);
    println!("sked {sked:#018x}");
    println!("sparse {sparse:#018x}");
    println!("unmapped_64k {unmapped_64k:#018x}");
    println!("poison {poison:#018x}");
    println!("pte_sys {pte_sys:#018x}");
    println!("pte_peer5 {pte_peer5:#018x}");
    println!("pte_vid_ro {pte_vid_ro:#018x}");
    println!("pde_vid {pde_vid:#018x}");
    println!("dual_big {dual_big:#018x}");
    println!("dual_small {dual_small:#018x}");
}
