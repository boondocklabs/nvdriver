// SPDX-License-Identifier: MIT

//! ACPI fields in the GSP system-information wire image.

use core::{ffi::c_void, ptr};
use kernel::bindings;

const JT_GUID: bindings::guid_t = bindings::guid_t {
    b: [
        0x51, 0xa3, 0xec, 0xcb, 0x7b, 0x06, 0x24, 0x49, 0x9c, 0xbd, 0xb4, 0x6b, 0x00, 0xb8, 0x6f,
        0x34,
    ],
};
const OPT_GUID: bindings::guid_t = bindings::guid_t {
    b: [
        0xf8, 0xd8, 0x86, 0xa4, 0xda, 0x0b, 0x1b, 0x47, 0xa7, 0x2b, 0x60, 0x42, 0xa6, 0xb5, 0xbe,
        0xe0,
    ],
};

struct Output(*mut bindings::acpi_object);
impl Drop for Output {
    fn drop(&mut self) {
        // ACPICA's allocate-buffer output uses the kernel allocator.
        unsafe { bindings::kfree(self.0.cast::<c_void>().cast_const()) };
    }
}

unsafe fn companion(dev: *mut bindings::device) -> bindings::acpi_handle {
    let fwnode = unsafe { (*dev).fwnode };
    if !unsafe { bindings::is_acpi_device_node(fwnode) } {
        return ptr::null_mut();
    }
    let acpi_dev = kernel::container_of!(fwnode, bindings::acpi_device, fwnode);
    unsafe { (*acpi_dev).handle }
}

unsafe fn output_ids(handle: bindings::acpi_handle, ids: *mut u32) -> Option<u32> {
    let mut ret = bindings::acpi_buffer {
        length: bindings::acpi_size::MAX,
        pointer: ptr::null_mut(),
    };
    let status = unsafe {
        bindings::acpi_evaluate_object(
            handle,
            c"_DOD".as_ptr().cast_mut().cast(),
            ptr::null_mut(),
            &mut ret,
        )
    };
    let object = Output(ret.pointer.cast());
    if status != 0
        || object.0.is_null()
        || unsafe { (*object.0).type_ } != bindings::ACPI_TYPE_PACKAGE
    {
        return None;
    }
    let package = unsafe { (*object.0).package };
    if package.count > 16 || (package.count != 0 && package.elements.is_null()) {
        return None;
    }
    for i in 0..package.count as usize {
        let element = unsafe { package.elements.add(i) };
        if unsafe { (*element).type_ } != bindings::ACPI_TYPE_INTEGER {
            unsafe { ids.cast::<u8>().write_bytes(0, 64) };
            return None;
        }
        unsafe { ids.add(i).write_unaligned((*element).integer.value as u32) };
    }
    Some(package.count.wrapping_mul(4))
}

unsafe fn dsm_word(
    handle: bindings::acpi_handle,
    guid: &bindings::guid_t,
    revision: u64,
    function: u64,
) -> Option<u32> {
    let mut input = 0u32;
    let mut arg = bindings::acpi_object {
        buffer: bindings::acpi_object__bindgen_ty_3 {
            type_: bindings::ACPI_TYPE_BUFFER,
            length: 4,
            pointer: (&raw mut input).cast(),
        },
    };
    let result =
        Output(unsafe { bindings::acpi_evaluate_dsm(handle, guid, revision, function, &mut arg) });
    if result.0.is_null() || unsafe { (*result.0).type_ } != bindings::ACPI_TYPE_BUFFER {
        return None;
    }
    let buffer = unsafe { (*result.0).buffer };
    if buffer.length != 4 || buffer.pointer.is_null() {
        return None;
    }
    Some(unsafe { buffer.pointer.cast::<u32>().read_unaligned() })
}

/// The caller holds a live device and a writable system-info image of at least 0x3a8 bytes.
pub(super) unsafe fn fill(dev: *mut bindings::device, image: *mut u8, primary: u8) {
    let handle = unsafe { companion(dev) };
    if handle.is_null() {
        return;
    }
    unsafe {
        image.add(0x0a0).write(1);
        let dod = output_ids(handle, image.add(0x0ac).cast());
        let dod_bytes = dod.unwrap_or(0);
        let dod_status: u32 = if dod.is_some() { 0 } else { 0xffff };
        image.add(0x0a4).cast::<u32>().write_unaligned(dod_status);
        image.add(0x0a8).cast::<u32>().write_unaligned(dod_bytes);

        let jt = dsm_word(handle, &JT_GUID, 0x103, 1);
        let jt_status: u32 = if jt.is_some() { 0 } else { 0xffff };
        if let Some(caps) = jt {
            image.add(0x0f0).cast::<u32>().write_unaligned(caps);
            image
                .add(0x0f4)
                .cast::<u16>()
                .write_unaligned(((caps & 0xfff00000) >> 20) as u16);
            // gpuSetGC6SBIOSCapabilities_IMPL accepts JT bit 0 at revisions 1.03/2.00.
            image.add(0x0f6).write(u8::from(
                caps & 1 != 0 && matches!(((caps & 0xfff00000) >> 20), 0x103 | 0x200),
            ));
        }
        image.add(0x0ec).cast::<u32>().write_unaligned(jt_status);

        let opt = if bindings::acpi_check_dsm(handle, &OPT_GUID, 0x100, 1 << 0x1a) {
            dsm_word(handle, &OPT_GUID, 0x100, 0x1a)
        } else {
            None
        };
        let opt_status: u32 = if opt.is_some() { 0 } else { 0xffff };
        if let Some(caps) = opt {
            image.add(0x340).cast::<u32>().write_unaligned(caps);
        }
        image.add(0x33c).cast::<u32>().write_unaligned(opt_status);

        bindings::_dev_info(
            dev,
            c"ga10x: ACPI sysinfo: primary=%u dod=%x(n=%u) jt=%x(caps=%x) opt=%x(caps=%x)\n"
                .as_ptr()
                .cast(),
            u32::from(primary),
            dod_status,
            dod_bytes / 4,
            jt_status,
            jt.unwrap_or(0),
            opt_status,
            opt.unwrap_or(0),
        );
    }
}
