// SPDX-License-Identifier: MIT

//! ACPI _ROM reads for a retained, driver-owned PCI device.

#[cfg(nv_rs_rom_fw_host)]
use crate::backend::bindings;
use core::ffi::c_void;
#[cfg(not(nv_rs_rom_fw_host))]
use kernel::bindings;

unsafe extern "C" {



#[cfg(CONFIG_ACPI)]
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    #[cfg(CONFIG_ACPI)]
    fn nv_rs_clock_store_process_context() -> bool;
}

struct PciRef(*mut c_void);

impl Drop for PciRef {
    fn drop(&mut self) {
        // SAFETY: Construction follows a successful nv_rs_pci_get.
        unsafe { nv_rs_pci_put(self.0) };
    }
}

/// Read the firmware ROM through its ACPI method.
/// # Safety
/// A non-null PCI pointer must refer to the caller's guarded device. Non-null
/// output pointers must be writable for their specified lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_rom_acpi_read(
    pci: *mut c_void,
    offset: u32,
    bytes: u32,
    destination: *mut c_void,
    nv_status: *mut u32,
) -> i32 {
    if nv_status.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if destination.is_null() {
        // SAFETY: Non-null output pointer is writable by contract.
        unsafe { nv_status.write(0x3d) };
        return 0;
    }
    if bytes > 4096 {
        // SAFETY: Non-null output pointer is writable by contract.
        unsafe { nv_status.write(0x1f) };
        return 0;
    }
    // SAFETY: The caller supplies a writable output buffer of the checked length.
    let dst = unsafe { core::slice::from_raw_parts_mut(destination.cast::<u8>(), bytes as usize) };
    match unsafe { read_chunk(pci, offset, dst) } {
        Ok(status) => {
            unsafe { nv_status.write(status) };
            0
        }
        Err(error) => error,
    }
}

/// The caller holds a live PCI operation guard through the read.
pub(crate) unsafe fn read_chunk(
    pci: *mut c_void,
    offset: u32,
    dst: &mut [u8],
) -> Result<u32, i32> {
    if dst.len() > 4096 {
        return Ok(0x1f);
    }
    let bytes = dst.len() as u32;
    let destination = dst.as_mut_ptr().cast::<c_void>();
    if pci.is_null() || !unsafe { nv_rs_pci_get(pci) } {
        return Err(-(bindings::ENODEV as i32));
    }
    let owner = PciRef(pci);
    // SAFETY: The PCI object remains retained until function exit.
    if unsafe { nv_rs_pci_is_removed(owner.0) } {
        return Err(-(bindings::ENODEV as i32));
    }
    #[cfg(CONFIG_ACPI)]
    unsafe { evaluate(&owner, offset, bytes, destination) }
    #[cfg(not(CONFIG_ACPI))]
    {
        let _ = (offset, bytes, destination);
        Ok(0x56)
    }
}

#[cfg(CONFIG_ACPI)]
unsafe fn evaluate(
    owner: &PciRef,
    offset: u32,
    bytes: u32,
    destination: *mut c_void,
) -> Result<u32, i32> {
    // SAFETY: The retained PCI device keeps the device pointer live.
    let device = unsafe { nv_rs_pci_device(owner.0) }.cast::<bindings::device>();
    if device.is_null() {
        return Ok(0x1f);
    }
    // SAFETY: Match Linux ACPI_COMPANION, validating the fwnode kind before
    // obtaining its enclosing acpi_device.
    #[cfg(not(nv_rs_rom_fw_host))]
    let handle = unsafe {
        let fwnode = (*device).fwnode;
        if !bindings::is_acpi_device_node(fwnode) {
            return Ok(0x1f);
        }
        let companion = fwnode
            .byte_sub(core::mem::offset_of!(bindings::acpi_device, fwnode))
            .cast::<bindings::acpi_device>();
        (*companion).handle
    };
    #[cfg(nv_rs_rom_fw_host)]
    let handle = crate::backend::acpi_handle();
    if handle.is_null() {
        return Ok(0x1f);
    }
    // SAFETY: This only checks whether ACPI evaluation can sleep.
    if !unsafe { nv_rs_clock_store_process_context() } {
        return Ok(0x56);
    }

    let mut args = [offset, bytes].map(|value| bindings::acpi_object {
        integer: bindings::acpi_object__bindgen_ty_1 {
            type_: bindings::ACPI_TYPE_INTEGER,
            value: value.into(),
        },
    });
    let mut input = bindings::acpi_object_list {
        count: 2,
        pointer: args.as_mut_ptr(),
    };
    let mut output = bindings::acpi_buffer {
        // ACPICA ACPI_ALLOCATE_BUFFER is (acpi_size)-1.
        length: bindings::acpi_size::MAX,
        pointer: core::ptr::null_mut(),
    };
    // SAFETY: ACPICA borrows the argument list and returns an owned output
    // allocation. It treats the NUL-terminated method name as read-only.
    let result = unsafe {
        bindings::acpi_evaluate_object(
            handle,
            c"_ROM".as_ptr().cast_mut().cast(),
            &mut input,
            &mut output,
        )
    };
    struct Output(*mut c_void);
    impl Drop for Output {
        fn drop(&mut self) {
            // SAFETY: ACPICA uses kernel allocation for ACPI_ALLOCATE_BUFFER.
            unsafe { bindings::kfree(self.0.cast_const()) };
        }
    }
    let output = Output(output.pointer);
    let object = output.0.cast::<bindings::acpi_object>();
    if result != 0 || object.is_null() {
        return Ok(0xffff);
    }
    // SAFETY: On success ACPICA initialized the result union. Read the buffer
    // member only after checking its discriminant.
    let buffer = unsafe {
        if (*object).type_ != bindings::ACPI_TYPE_BUFFER {
            return Ok(0xffff);
        }
        (*object).buffer
    };
    if buffer.length < bytes || (buffer.pointer.is_null() && bytes != 0) {
        return Ok(0xffff);
    }
    // SAFETY: The PCI reference still pins the owner after ACPI evaluation.
    if unsafe { nv_rs_pci_is_removed(owner.0) } {
        return Err(-(bindings::ENODEV as i32));
    }
    // The kernel module builds without a compiler-generated bulk-copy call.
    // Both buffers are live for bytes and are independent allocations.
    let destination = destination.cast::<u8>();
    for offset in 0..bytes as usize {
        // SAFETY: The ACPI result and the destination cover this offset.
        unsafe {
            destination
                .add(offset)
                .write_volatile(buffer.pointer.add(offset).read_volatile());
        }
    }
    Ok(0)
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_get;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_is_removed;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_put;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_get(pci: *mut c_void) -> bool;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
    fn nv_rs_pci_put(pci: *mut c_void);
}
