// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    fixture_fw_compare, fixture_fw_fail, fixture_fw_heap, fixture_fw_pages, fixture_fw_uc,
    fixture_fw_wb, fixture_pci_close, fixture_pci_create, fixture_pci_remove,
};

pub(crate) fn check() {
    unsafe {
        let pci = fixture_pci_create();
        let mut context = ptr::null_mut();
        assert_eq!(nv_rs_rom_fw_create(pci, 32, 4096, &mut context), 0);
        let mut spec = Spec {
            bytes: 0,
            alignment: 0,
            address_space: 1,
            cpu_cache: 1,
            physically_contiguous: 1,
            reserved: 0,
            flags: 0,
        };
        let mut token = u64::MAX;
        assert_eq!(nv_rs_rom_fw_desc_create(context, &spec, &mut token), EINVAL);
        assert_eq!(token, 0);
        spec.bytes = 64;
        spec.address_space = 2;
        assert_eq!(
            nv_rs_rom_fw_desc_create(context, &spec, &mut token),
            EOPNOTSUPP
        );
        spec.address_space = 1;
        assert_eq!(nv_rs_rom_fw_desc_create(context, &spec, &mut token), 0);
        assert_ne!(token, 0);
        assert_eq!(nv_rs_rom_fw_tag(context, token, 61), 0);

        let mut cookie = 0;
        let mut info = core::mem::MaybeUninit::<Info>::uninit();
        let data = [0x5a; 64];
        assert_eq!(nv_rs_rom_fw_allocate(context, token), 0);
        assert_eq!(
            nv_rs_rom_fw_map(context, token, 1, 64, 1, 3, &mut cookie),
            EINVAL
        );
        assert_eq!(
            nv_rs_rom_fw_map(context, token, 0, 64, 1, 3, &mut cookie),
            0
        );
        assert_ne!(cookie, 0);
        assert_eq!(
            nv_rs_rom_fw_copy(context, token, cookie + 1, data.as_ptr(), 64),
            EINVAL
        );
        assert_eq!(
            nv_rs_rom_fw_copy(context, token, cookie, data.as_ptr(), 64),
            0
        );
        assert_eq!(nv_rs_rom_fw_info(context, token, info.as_mut_ptr()), EINVAL);
        assert_eq!(nv_rs_rom_fw_free(context, token), EBUSY);
        assert_eq!(nv_rs_rom_fw_destroy(context, token), EBUSY);
        assert_eq!(nv_rs_rom_fw_close(context), EBUSY);
        assert_eq!(nv_rs_rom_fw_unmap(context, token, cookie + 1), EINVAL);
        assert_eq!(nv_rs_rom_fw_unmap(context, token, cookie), 0);
        assert_eq!(nv_rs_rom_fw_info(context, token, info.as_mut_ptr()), 0);
        let record = info.assume_init_ref();
        assert_eq!(
            (
                record.cpu_cache,
                record.physically_contiguous,
                record.tag,
                record.copied
            ),
            (1, 1, 61, 1)
        );
        assert_eq!(fixture_fw_compare(data.as_ptr(), 64), 1);
        assert_eq!(nv_rs_rom_fw_free(context, token), 0);
        assert_eq!(nv_rs_rom_fw_destroy(context, token), 0);
        assert_eq!(nv_rs_rom_fw_destroy(context, token), EINVAL);

        assert_eq!(nv_rs_rom_fw_desc_create(context, &spec, &mut token), 0);
        fixture_fw_fail(7, 1);
        assert_eq!(nv_rs_rom_fw_allocate(context, token), ERANGE);
        assert_eq!(
            nv_rs_rom_fw_map(context, token, 0, 64, 1, 3, &mut cookie),
            EINVAL
        );
        assert_eq!(nv_rs_rom_fw_info(context, token, info.as_mut_ptr()), EINVAL);
        assert_eq!(nv_rs_rom_fw_free(context, token), 0);
        assert_eq!(nv_rs_rom_fw_destroy(context, token), 0);
        fixture_fw_fail(7, 0);

        // get_free_pages returns the direct CPU address or zero atomically.
        let cache_changes = (fixture_fw_uc(), fixture_fw_wb());
        assert_eq!(nv_rs_rom_fw_desc_create(context, &spec, &mut token), 0);
        fixture_fw_fail(1, 1);
        assert_eq!(nv_rs_rom_fw_allocate(context, token), ENOMEM);
        assert_eq!(fixture_fw_pages(), 0);
        assert_eq!((fixture_fw_uc(), fixture_fw_wb()), cache_changes);
        assert_eq!(
            nv_rs_rom_fw_map(context, token, 0, 64, 1, 3, &mut cookie),
            EINVAL
        );
        assert_eq!(nv_rs_rom_fw_free(context, token), 0);
        assert_eq!(nv_rs_rom_fw_destroy(context, token), 0);

        assert_eq!(nv_rs_rom_fw_desc_create(context, &spec, &mut token), 0);
        assert_eq!(nv_rs_rom_fw_allocate(context, token), 0);
        assert_eq!(
            nv_rs_rom_fw_map(context, token, 0, 64, 1, 3, &mut cookie),
            0
        );
        assert_eq!(
            nv_rs_rom_fw_copy(context, token, cookie, data.as_ptr(), 64),
            0
        );
        assert_eq!(nv_rs_rom_fw_unmap(context, token, cookie), 0);
        fixture_pci_remove(pci);
        assert_eq!(nv_rs_rom_fw_info(context, token, info.as_mut_ptr()), ENODEV);
        assert_eq!(nv_rs_rom_fw_free(context, token), 0);
        assert_eq!(nv_rs_rom_fw_destroy(context, token), 0);
        assert_eq!(nv_rs_rom_fw_close(context), 0);
        assert_eq!(fixture_pci_close(pci), 0);
        assert_eq!((fixture_fw_pages(), fixture_fw_heap()), (0, 0));
    }
}
