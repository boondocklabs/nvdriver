fn pde(big: (u64, bool), small: (u64, bool)) -> u64 {
    let (big_phys, big_video) = big;
    let (small_phys, small_video) = small;
    let (big_aperture, big_mask) = if big_video {
        (NV_MMU_PDE_APERTURE_BIG_VIDEO_MEMORY, 0x01ff_ffff)
    } else {
        (NV_MMU_PDE_APERTURE_BIG_SYSTEM_COHERENT_MEMORY, 0x0fff_ffff)
    };
    let (small_aperture, small_mask) = if small_video {
        (NV_MMU_PDE_APERTURE_SMALL_VIDEO_MEMORY, 0x01ff_ffff)
    } else {
        (
            NV_MMU_PDE_APERTURE_SMALL_SYSTEM_COHERENT_MEMORY,
            0x0fff_ffff,
        )
    };
    let big_addr = (big_phys >> NV_MMU_PDE_ADDRESS_SHIFT) & big_mask;
    let small_addr = (small_phys >> NV_MMU_PDE_ADDRESS_SHIFT) & small_mask;
    big_aperture
        | (big_addr << 4)
        | (small_aperture << 32)
        | (NV_MMU_PDE_VOL_SMALL_TRUE << 34)
        | (NV_MMU_PDE_VOL_BIG_TRUE << 35)
        | (small_addr << 36)
}

enum Aperture {
    Video,
    Peer(u64),
    SystemCoherent,
}

fn pte(aperture: Aperture, phys: u64, read_only: bool, cached: bool) -> u64 {
    let (aperture, mask, peer) = match aperture {
        Aperture::Video => (NV_MMU_PTE_APERTURE_VIDEO_MEMORY, 0x01ff_ffff, 0),
        Aperture::Peer(id) => (NV_MMU_PTE_APERTURE_PEER_MEMORY, 0x01ff_ffff, id & 7),
        Aperture::SystemCoherent => (NV_MMU_PTE_APERTURE_SYSTEM_COHERENT_MEMORY, 0x0fff_ffff, 0),
    };
    let addr = (phys >> NV_MMU_PTE_ADDRESS_SHIFT) & mask;
    let mut flags = NV_MMU_PTE_VALID_TRUE | (NV_MMU_PTE_KIND_PITCH << 36);
    if read_only {
        flags |= (NV_MMU_PTE_READ_ONLY_TRUE << 2) | (NV_MMU_PTE_WRITE_DISABLE_TRUE << 63);
    }
    if !cached {
        flags |= NV_MMU_PTE_VOL_TRUE << 32;
    }
    flags | (addr << 4) | (peer << 29) | (aperture << 33)
}

fn main() {
    let sked = NV_MMU_PTE_VALID_TRUE | (0xca << 36);
    let poison = pte(Aperture::Video, 0x1bad000000, true, false) | (NV_MMU_PTE_PRIVILEGE_TRUE << 1);
    println!("sked {sked:#018x}");
    println!("poison {poison:#018x}");
    println!(
        "sys_rwa_uc {:#018x}",
        pte(Aperture::SystemCoherent, 0x123456000, false, false)
    );
    println!(
        "vid_ro_c {:#018x}",
        pte(Aperture::Video, 0x7fdf0000, true, true)
    );
    println!(
        "peer3_rw_c {:#018x}",
        pte(Aperture::Peer(3), 0x80001000, false, true)
    );
    println!(
        "pde_dual {:#018x}",
        pde((0x7ffe0000, true), (0x100001000, false))
    );
}
