// SPDX-License-Identifier: MIT

//! Standalone 580 connector and display attribute ioctls.

use super::{check, owner_lock, queries, File, Request, State, Status, EINVAL};
use kernel::transmute::FromBytes;

const DIGITAL_SIGNAL: u32 = 19;
const DPMS: u32 = 29;

#[repr(C)]
#[derive(Default)]
struct ValidValues {
    value_type: u32,
    flags: u32,
    min_or_mask: i64,
    max: i64,
}

const _: () = assert!(core::mem::size_of::<ValidValues>() == 24);

impl ValidValues {
    fn encode(&self) -> [u8; 24] {
        let mut reply = [0; 24];
        reply[0] = u8::from(self.flags & 1 != 0);
        reply[1] = u8::from(self.flags & 2 != 0);
        // Translate the core's types to NvKmsAttributeValidValuesCommonReply.
        let wire_type: u32 = match self.value_type {
            1 => {
                reply[8..12].copy_from_slice(&(self.min_or_mask as u32).to_ne_bytes());
                2 // INTBITS
            }
            2 => 1, // BOOLEAN
            _ => {
                reply[8..16].copy_from_slice(&self.min_or_mask.to_ne_bytes());
                reply[16..24].copy_from_slice(&self.max.to_ne_bytes());
                3 // RANGE
            }
        };
        reply[4..8].copy_from_slice(&wire_type.to_ne_bytes());
        reply
    }
}

#[repr(C)]
struct SetRequest {
    prefix: [u32; 4],
    value: i64,
}

// SAFETY: All fields are integer types with no invalid bit patterns.
unsafe impl FromBytes for SetRequest {}
const _: () = assert!(core::mem::size_of::<SetRequest>() == 24);

unsafe extern "C" {
    fn nv_rs_nvkms_validate_set_dpy_attribute(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        dpy: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_dpy_attribute(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        dpy: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_dpy_attribute_valid_values(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        dpy: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_disp_attribute(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_disp_attribute(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_disp_attribute_valid_values(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
    ) -> i32;
    fn nv_rs_nvkms_dpy_attr_set(gpu: u32, dpy: u32, attr: u32, value: i64) -> i32;
    fn nv_rs_nvkms_dpy_attr_get(gpu: u32, dpy: u32, attr: u32, value: *mut i64) -> i32;
    fn nv_rs_nvkms_dpy_attr_valid(attr: u32, out: *mut ValidValues) -> i32;
    fn nv_rs_nvkms_disp_attr_set(gpu: u32, display: u32, attr: u32, value: i64) -> i32;
    fn nv_rs_nvkms_disp_attr_get(gpu: u32, display: u32, attr: u32, value: *mut i64) -> i32;
    fn nv_rs_nvkms_disp_attr_valid(attr: u32, out: *mut ValidValues) -> i32;
}

enum Target {
    Connector { dpy: u32, signal: i64 },
    Display(u32),
}

struct Attribute {
    gpu: u32,
    target: Target,
    attr: u32,
}

impl Attribute {
    // The caller holds the NVKMS ownership mutex for the core display state.
    fn set(&self, value: i64) -> Status {
        check(unsafe {
            match self.target {
                Target::Connector { dpy, .. } => {
                    nv_rs_nvkms_dpy_attr_set(self.gpu, dpy, self.attr, value)
                }
                Target::Display(display) => {
                    nv_rs_nvkms_disp_attr_set(self.gpu, display, self.attr, value)
                }
            }
        })
    }

    fn get(&self) -> Status<i64> {
        let mut value = 0;
        check(unsafe {
            match self.target {
                Target::Connector { dpy, .. } => {
                    nv_rs_nvkms_dpy_attr_get(self.gpu, dpy, self.attr, &mut value)
                }
                Target::Display(display) => {
                    nv_rs_nvkms_disp_attr_get(self.gpu, display, self.attr, &mut value)
                }
            }
        })?;
        if let Target::Connector { signal, .. } = self.target {
            if self.attr == DIGITAL_SIGNAL {
                value = signal;
            }
        }
        Ok(value)
    }

    fn valid_values(&self) -> Status<[u8; 24]> {
        let mut values = ValidValues::default();
        check(unsafe {
            match self.target {
                Target::Connector { .. } => nv_rs_nvkms_dpy_attr_valid(self.attr, &mut values),
                Target::Display(_) => nv_rs_nvkms_disp_attr_valid(self.attr, &mut values),
            }
        })?;
        Ok(values.encode())
    }
}

enum Action {
    Set(i64),
    Get,
    ValidValues,
}

fn apply(
    file: &File,
    request: &Request,
    action: Action,
    find_attribute: impl FnOnce(&State) -> Status<Attribute>,
) -> Status {
    match action {
        Action::Set(value) => {
            {
                let _owner = owner_lock();
                file.with_state(|state| find_attribute(state)?.set(value))?;
            }
            request.write(24, &0_u32)
        }
        Action::Get => {
            let value = {
                let _owner = owner_lock();
                file.with_state(|state| find_attribute(state)?.get())?
            };
            request.write(16, &value)
        }
        Action::ValidValues => {
            let reply = file.with_state(|state| find_attribute(state)?.valid_values())?;
            request.write(16, &reply)
        }
    }
}

fn connector(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    let (prefix, action) = match request.command {
        22 => {
            request.exact(32)?;
            let data = request.read::<SetRequest>()?;
            (data.prefix, Action::Set(data.value))
        }
        23 => {
            request.exact(24)?;
            (request.read()?, Action::Get)
        }
        24 => {
            request.exact(40)?;
            (request.read()?, Action::ValidValues)
        }
        _ => return Err(EINVAL),
    };
    let [handle, display, dpy, attr] = prefix;
    let display = abi.display(display);
    let attr = if abi.since_615() { super::wire::protocol::dpy_attr_from_615(attr) } else { attr };
    let validate = match action {
        Action::Set(_) => nv_rs_nvkms_validate_set_dpy_attribute,
        Action::Get => nv_rs_nvkms_validate_get_dpy_attribute,
        Action::ValidValues => nv_rs_nvkms_validate_get_dpy_attribute_valid_values,
    };
    check(unsafe { validate(request.address, request.size, handle, display, dpy) })?;
    if let (DPMS, Action::Set(value)) = (attr, &action) {
        // Owner -> file -> KMS. Never publish an attribute for a failed command.
        {
            let _owner = owner_lock();
            file.with_state(|state| {
                let (device, signal) = queries::connector_digital_signal(state, handle, display, dpy)?;
                if !(0..=3).contains(value) {
                    return Err(EINVAL);
                }
                super::permissions::check_dpy(file, device, display, dpy)?;
                if signal == 2 {
                    // DP requires DPCD D0/D3, not the TMDS power control.
                    return Err(super::EOPNOTSUPP);
                }
                #[cfg(nv_rs_modeset_unified)]
                {
                    let output = unsafe { device.display.as_ref() }
                        .ok_or(-(kernel::bindings::ENODEV as i32))?;
                    let power = Attribute { gpu: device.gpu, target: Target::Connector { dpy, signal }, attr };
                    let previous = power.get()?;
                    // Reserve the registry entry before changing hardware.
                    power.set(*value)?;
                    if let Err(error) = output.set_monitor_power(dpy, *value == 0) {
                        power.set(previous)?;
                        return Err(error);
                    }
                    Ok(())
                }
                #[cfg(not(nv_rs_modeset_unified))]
                Err(super::EOPNOTSUPP)
            })?;
        }
        return request.write(24, &0_u32);
    }
    apply(file, request, action, |state| {
        let (device, signal) = queries::connector_digital_signal(state, handle, display, dpy)?;
        Ok(Attribute {
            gpu: device.gpu,
            target: Target::Connector { dpy, signal },
            attr,
        })
    })
}

fn display(file: &File, request: &Request) -> Status {
    let ([handle, display, attr], action) = match request.command {
        25 => {
            request.exact(32)?;
            let data = request.read::<SetRequest>()?;
            let [handle, display, attr, _pad] = data.prefix;
            ([handle, display, attr], Action::Set(data.value))
        }
        26 => {
            request.exact(24)?;
            (request.read()?, Action::Get)
        }
        27 => {
            request.exact(40)?;
            (request.read()?, Action::ValidValues)
        }
        _ => return Err(EINVAL),
    };
    let validate = match action {
        Action::Set(_) => nv_rs_nvkms_validate_set_disp_attribute,
        Action::Get => nv_rs_nvkms_validate_get_disp_attribute,
        Action::ValidValues => nv_rs_nvkms_validate_get_disp_attribute_valid_values,
    };
    check(unsafe { validate(request.address, request.size, handle, display) })?;
    apply(file, request, action, |state| {
        let device = queries::display_device(state, handle, display)?;
        Ok(Attribute {
            gpu: device.gpu,
            target: Target::Display(display),
            attr,
        })
    })
}

pub(super) fn ioctl(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    if request.command < 25 {
        connector(file, request, abi)
    } else {
        display(file, request)
    }
}
