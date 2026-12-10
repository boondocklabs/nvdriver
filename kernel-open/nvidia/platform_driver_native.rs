// SPDX-License-Identifier: MIT

//! Opt-in Tegra194 GV11B platform bus integration.

use core::{
    ffi::c_void,
    mem::MaybeUninit,
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
#[cfg(not(nv_rs_platform_host))]
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b,
    ffi::c_char,
};

#[cfg(nv_rs_platform_host)]
use core::ffi::c_char;
#[cfg(nv_rs_platform_host)]
use crate::host::{GFP_KERNEL, KBox, bindings as b};

const NAME: &core::ffi::CStr = c"nvidia_rs_gv11b";
const BOOT42_OFFSET: u64 = 0xa00;
const MIN_BAR0: u64 = BOOT42_OFFSET + 4;
const GV11B_CHIP: u32 = 0x15b;
const RESET_OPTIONAL_EXCLUSIVE: u32 = (1 << 1) | (1 << 2);
const ENODEV: i32 = -(b::ENODEV as i32);
const EINVAL: i32 = -(b::EINVAL as i32);
const ENXIO: i32 = -(b::ENXIO as i32);
const ERANGE: i32 = -(b::ERANGE as i32);
const EIO: i32 = -(b::EIO as i32);

#[cfg(not(nv_rs_platform_host))]
#[repr(transparent)]
struct Parameter {
    _record: b::kernel_param,
}
// SAFETY: Linux serializes access to module parameter records. The parameter is read-only.
#[cfg(not(nv_rs_platform_host))]
unsafe impl Sync for Parameter {}

static mut ENABLED: bool = false;
static mut REGISTERED: bool = false;

#[cfg(not(nv_rs_platform_host))]
#[used(compiler)]
#[link_section = "__param"]
static TEGRA: Parameter = Parameter {
    _record: b::kernel_param {
        name: c"tegra_gv11b".as_ptr().cast(),
        mod_: &raw mut b::__this_module,
        ops: &raw const b::param_ops_bool,
        perm: 0o400,
        level: -1,
        flags: 0,
        __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
            arg: (&raw mut ENABLED).cast(),
        },
    },
};

#[cfg(not(nv_rs_platform_host))]
#[used(compiler)]
#[link_section = ".modinfo"]
static PARAM_TYPE: [u8; b"parmtype=tegra_gv11b:bool\0".len()] = *b"parmtype=tegra_gv11b:bool\0";
#[cfg(not(nv_rs_platform_host))]
#[used(compiler)]
#[link_section = ".modinfo"]
static PARAM_INFO: [u8; b"parm=tegra_gv11b:Opt-in Tegra194 internal GV11B platform binding\0"
    .len()] = *b"parm=tegra_gv11b:Opt-in Tegra194 internal GV11B platform binding\0";

type Reader = unsafe extern "C" fn(*mut c_void, u64, *mut u32) -> i32;

#[allow(improper_ctypes)]
unsafe extern "C" {
    fn __devm_reset_control_get(
        dev: *mut b::device,
        name: *const c_char,
        index: i32,
        flags: u32,
    ) -> *mut c_void;
    fn reset_control_assert(reset: *mut c_void) -> i32;
    fn reset_control_deassert(reset: *mut c_void) -> i32;
    fn nv_rs_rmapi_platform_remove(dev: *mut b::device);
}

fn result(status: i32) -> Result<(), i32> {
    if status < 0 {
        Err(status)
    } else {
        Ok(())
    }
}

fn checked_pointer<T>(pointer: *mut T) -> Result<*mut T, i32> {
    if pointer.addr() >= usize::MAX - 4094 {
        Err(pointer.addr() as i32)
    } else {
        Ok(pointer)
    }
}

struct Bar {
    registers: *mut c_void,
    physical: u64,
    bytes: u64,
}

impl Bar {
    unsafe fn map(pdev: *mut b::platform_device, index: u32, minimum: u64) -> Result<Self, i32> {
        let resource = unsafe { b::platform_get_resource(pdev, b::IORESOURCE_MEM, index) };
        let (physical, bytes) = if resource.is_null() {
            (0, 0)
        } else {
            let (start, end) = unsafe { ((*resource).start, (*resource).end) };
            (
                start,
                end.checked_sub(start)
                    .and_then(|length| length.checked_add(1))
                    .unwrap_or(0),
            )
        };
        if bytes < minimum {
            return Err(ENXIO);
        }
        let registers = if bytes == 0 {
            ptr::null_mut()
        } else {
            checked_pointer(unsafe { b::devm_ioremap_resource(&raw mut (*pdev).dev, resource) })?
        };
        Ok(Self {
            registers,
            physical,
            bytes,
        })
    }

    fn read32(&self, offset: u64) -> Result<u32, i32> {
        if offset & 3 != 0 {
            return Err(EINVAL);
        }
        if self.bytes < 4 || offset > self.bytes.wrapping_sub(4) {
            return Err(ERANGE);
        }
        // BAR0 remains mapped and powered until RMAPI has synchronously retired its reader.
        Ok(unsafe { b::readl(self.registers.cast::<u8>().add(offset as usize).cast()) })
    }
}

struct Power {
    device: *mut b::device,
    clocks: [*mut b::clk; 3],
    reset: *mut c_void,
}

impl Power {
    unsafe fn start(device: *mut b::device) -> Result<Self, i32> {
        let clocks = [c"gpu", c"pwr", c"fuse"];
        let mut resources = [ptr::null_mut(); 3];
        for (clock, name) in resources.iter_mut().zip(clocks) {
            *clock =
                checked_pointer(unsafe { b::devm_clk_get_optional(device, name.as_ptr().cast()) })?;
        }
        // BPMP's generic power domain is responsible for reset when attached.
        let reset = if unsafe { (*device).pm_domain.is_null() } {
            checked_pointer(unsafe {
                __devm_reset_control_get(
                    device,
                    c"gpu".as_ptr().cast(),
                    0,
                    RESET_OPTIONAL_EXCLUSIVE,
                )
            })?
        } else {
            ptr::null_mut()
        };
        unsafe { b::pm_runtime_enable(device) };
        let status = unsafe { b::__pm_runtime_resume(device, b::RPM_GET_PUT as i32) };
        if status < 0 {
            // pm_runtime_resume_and_get undoes the usage reference on failure.
            let usage =
                unsafe { AtomicI32::from_ptr(&raw mut (*device).power.usage_count.counter) };
            let _ = usage.try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count != 0).then_some(count.wrapping_sub(1))
            });
            unsafe { b::__pm_runtime_disable(device, true) };
            return Err(status);
        }

        let mut power = Self {
            device,
            clocks: [ptr::null_mut(); 3],
            reset: ptr::null_mut(),
        };
        for (enabled, clock) in power.clocks.iter_mut().zip(resources) {
            if !clock.is_null() {
                result(unsafe { b::clk_prepare(clock) })?;
                let status = unsafe { b::clk_enable(clock) };
                if status < 0 {
                    unsafe { b::clk_unprepare(clock) };
                    return Err(status);
                }
                *enabled = clock;
            }
        }
        if !reset.is_null() {
            result(unsafe { reset_control_deassert(reset) })?;
            power.reset = reset;
        }
        Ok(power)
    }
}

impl Drop for Power {
    fn drop(&mut self) {
        unsafe {
            if !self.reset.is_null() {
                reset_control_assert(self.reset);
            }
            for &clock in self.clocks.iter().rev() {
                if !clock.is_null() {
                    b::clk_disable(clock);
                    b::clk_unprepare(clock);
                }
            }
            b::__pm_runtime_idle(self.device, b::RPM_GET_PUT as i32);
            b::__pm_runtime_disable(self.device, true);
        }
    }
}

struct Gpu {
    bar0: Bar,
    _power: Power,
    listed: bool,
}

unsafe extern "C" fn read_register(cookie: *mut c_void, offset: u64, output: *mut u32) -> i32 {
    if output.is_null() {
        return EINVAL;
    }
    // RMAPI invokes this reader under its node lock. Removal clears the reader under
    // the same lock before it releases the device's power references.
    match unsafe { (&*cookie.cast::<Gpu>()).bar0.read32(offset) } {
        Ok(value) => {
            unsafe { output.write(value) };
            0
        }
        Err(error) => error,
    }
}

unsafe fn set_dma_width(device: *mut b::device) -> Result<u8, i32> {
    for bits in [40u8, 36, 32] {
        let mask = (1u64 << bits) - 1;
        if unsafe { b::dma_set_mask(device, mask) } == 0
            && unsafe { b::dma_set_coherent_mask(device, mask) } == 0
        {
            return Ok(bits);
        }
    }
    Err(EIO)
}

unsafe fn bind(pdev: *mut b::platform_device) -> Result<(), i32> {
    if !unsafe { ptr::read(&raw const ENABLED) } {
        return Err(ENODEV);
    }
    let device = unsafe { &raw mut (*pdev).dev };
    let bar0 = unsafe { Bar::map(pdev, 0, MIN_BAR0) }?;
    let bar1 = unsafe { Bar::map(pdev, 1, 0) }?;
    let dma_bits = unsafe { set_dma_width(device) }?;
    let power = unsafe { Power::start(device) }?;

    let stall = unsafe { b::platform_get_irq(pdev, 0) };
    result(stall)?;
    unsafe { b::platform_get_irq_optional(pdev, 1) };
    let boot0 = bar0.read32(0)?;
    let boot42 = bar0.read32(BOOT42_OFFSET)?;
    if boot0 == u32::MAX || (boot42 >> 20) & 0x3ff != GV11B_CHIP {
        return Err(ENODEV);
    }

    let bars = [bar0.physical, bar0.bytes, bar1.physical, bar1.bytes];
    let gpu = KBox::new(
        Gpu {
            bar0,
            _power: power,
            listed: false,
        },
        GFP_KERNEL,
    )
    .map_err(|_| -(b::ENOMEM as i32))?;
    let gpu = KBox::into_raw(gpu);
    unsafe {
        (*device).driver_data = gpu.cast();
        let minor = nv_rs_rmapi_platform_add(
            device,
            boot0,
            GV11B_CHIP as u16,
            stall as u32,
            dma_bits,
            &bars,
            read_register,
            gpu.cast(),
        );
        (*gpu).listed = minor >= 0;
        #[cfg(all(not(nv_rs_platform_host), CONFIG_HWMON))]
        crate::hwmon_impl::register_gv11b(
            device,
            crate::rmapi_ioctl_native::rmapi_pci_node::platform_gpu_id(),
            core::ptr::NonNull::new((*gpu)._power.clocks[0]),
        );
        #[cfg(not(nv_rs_platform_host))]
        if minor < 0 {
            b::_printk(
                c"\x014nvidia_rs: GV11B not listed on RMAPI (%d)\n"
                    .as_ptr()
                    .cast(),
                minor,
            );
        }
        #[cfg(not(nv_rs_platform_host))]
        b::_printk(
            c"\x016nvidia_rs: GV11B platform probe boot0=0x%08x boot42=0x%08x dma=%u-bit irq=%d\n"
                .as_ptr()
                .cast(),
            boot0,
            boot42,
            u32::from(dma_bits),
            stall,
        );
    }
    Ok(())
}

unsafe extern "C" fn probe(pdev: *mut b::platform_device) -> i32 {
    unsafe { bind(pdev) }.err().unwrap_or(0)
}

unsafe extern "C" fn remove(pdev: *mut b::platform_device) {
    let device = unsafe { &raw mut (*pdev).dev };
    #[cfg(all(not(nv_rs_platform_host), CONFIG_HWMON))]
    crate::hwmon_impl::unregister_device(device);
    let gpu =
        unsafe { ptr::replace(&raw mut (*device).driver_data, ptr::null_mut()).cast::<Gpu>() };
    if !gpu.is_null() {
        unsafe {
            if (*gpu).listed {
                nv_rs_rmapi_platform_remove(device);
            }
            drop(KBox::from_raw(gpu));
        }
    }
}

// Deliberately omit MODULE_DEVICE_TABLE. The opt-in parameter governs registration.
static mut OF_MATCH: [b::of_device_id; 2] = [
    {
        const MATCH: &[u8] = b"nvidia,gv11b";
        let mut id: b::of_device_id = unsafe { MaybeUninit::zeroed().assume_init() };
        let mut index = 0;
        while index < MATCH.len() {
            id.compatible[index] = MATCH[index] as c_char;
            index += 1;
        }
        id
    },
    unsafe { MaybeUninit::zeroed().assume_init() },
];

static mut DRIVER: b::platform_driver = b::platform_driver {
    probe: Some(probe),
    remove: Some(remove),
    driver: b::device_driver {
        name: NAME.as_ptr().cast(),
        of_match_table: (&raw const OF_MATCH).cast(),
        ..unsafe { MaybeUninit::zeroed().assume_init() }
    },
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_platform_driver_register() -> i32 {
    if !unsafe { ptr::read(&raw const ENABLED) } {
        return 0;
    }
    unsafe {
        let rc = b::__platform_driver_register(
            &raw mut DRIVER,
            &raw mut b::__this_module,
            NAME.as_ptr().cast(),
        );
        REGISTERED = rc == 0;
        rc
    }
}

#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_platform_driver_unregister() {
    unsafe {
        if REGISTERED {
            b::platform_driver_unregister(&raw mut DRIVER);
            REGISTERED = false;
        }
    }
}

#[cfg(nv_rs_platform_host)]
#[path = "../../tests/platform-mock/probe.rs"]
mod host_probe;

// Direct same-crate Tegra RMAPI call.
#[cfg(nv_rs_unified)]
use crate::rmapi_ioctl_native::rmapi_pci_node::nv_rs_rmapi_platform_add;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
#[allow(improper_ctypes)]
unsafe extern "C" {
    fn nv_rs_rmapi_platform_add(
        dev: *mut b::device,
        boot0: u32,
        chip: u16,
        irq: u32,
        dma_bits: u8,
        bars: *const [u64; 4],
        read32: Reader,
        cookie: *mut c_void,
    ) -> i32;
}
