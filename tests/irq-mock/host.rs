// SPDX-License-Identifier: MIT

//! PCI vector, module-reference, and handler model for the native IRQ adapter.

use core::{
    cell::{Cell, RefCell, UnsafeCell},
    ffi::c_void,
    mem::MaybeUninit,
    ptr,
};

pub(super) struct Opaque<T>(UnsafeCell<MaybeUninit<T>>);

impl<T> Opaque<T> {
    pub(super) fn uninit() -> Self {
        Self(UnsafeCell::new(MaybeUninit::uninit()))
    }

    pub(super) fn get(&self) -> *mut T {
        self.0.get().cast()
    }
}

pub(super) struct Pci {
    pub(super) pdev: bindings::pci_dev,
    pub(super) removed: Cell<bool>,
    pub(super) refs: Cell<u32>,
}

impl Pci {
    pub(super) fn new() -> Self {
        Self {
            pdev: bindings::pci_dev::default(),
            removed: Cell::new(false),
            refs: Cell::new(1),
        }
    }

    pub(super) fn pointer(&mut self) -> *mut c_void {
        (self as *mut Self).cast()
    }
}

type HandlerFn = unsafe extern "C" fn(i32, *mut c_void) -> u32;

#[derive(Clone, Copy)]
pub(super) struct Handler {
    pub(super) top: HandlerFn,
    pub(super) thread: HandlerFn,
    pub(super) cookie: *mut c_void,
    pub(super) flags: usize,
    pub(super) enabled: bool,
    pub(super) synced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Route(pub(super) u32, pub(super) u32, pub(super) u32);

pub(super) struct State {
    pub(super) module_refs: u32,
    pub(super) allocated_vectors: i32,
    handlers: [Option<Handler>; 32],
    pub(super) hard_syncs: u32,
    pub(super) nosync_disables: u32,
    pub(super) syncs: u32,
    pub(super) enables: u32,
    pub(super) disables: u32,
    pub(super) intx_disabled: u32,
    pub(super) intx_enabled: u32,
    pub(super) attempts: Vec<Route>,
    pub(super) rejected_modes: u32,
    pub(super) fail_alloc: bool,
    pub(super) fail_request: Option<usize>,
    pub(super) vector_result: i32,
    pub(super) choose_mode: u32,
    pub(super) module_available: bool,
    pub(super) runtime_kthread: bool,
    pub(super) allow_warning: bool,
    pub(super) warning: Option<u32>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            module_refs: 0,
            allocated_vectors: 0,
            handlers: [None; 32],
            hard_syncs: 0,
            nosync_disables: 0,
            syncs: 0,
            enables: 0,
            disables: 0,
            intx_disabled: 0,
            intx_enabled: 0,
            attempts: Vec::new(),
            rejected_modes: 0,
            fail_alloc: false,
            fail_request: None,
            vector_result: 2,
            choose_mode: bindings::PCI_IRQ_MSIX,
            module_available: true,
            runtime_kthread: false,
            allow_warning: false,
            warning: None,
        }
    }
}

impl State {
    pub(super) fn requested(&self) -> usize {
        self.handlers.iter().flatten().count()
    }
}

thread_local! {
    static MODEL: RefCell<State> = RefCell::new(State::default());
}

pub(super) fn inspect<T>(read: impl FnOnce(&State) -> T) -> T {
    MODEL.with(|state| read(&state.borrow()))
}

pub(super) fn configure<T>(write: impl FnOnce(&mut State) -> T) -> T {
    MODEL.with(|state| write(&mut state.borrow_mut()))
}

pub(super) fn reset() {
    configure(|state| {
        assert_eq!(
            (
                state.module_refs,
                state.allocated_vectors,
                state.requested()
            ),
            (0, 0, 0)
        );
        *state = State::default();
    });
}

pub(super) fn handler(index: usize) -> Handler {
    inspect(|state| state.handlers[index].unwrap())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_get(pci: *mut c_void) -> bool {
    let Some(pci) = (unsafe { pci.cast::<Pci>().as_ref() }) else {
        return false;
    };
    let refs = pci.refs.get();
    if refs == 0 {
        return false;
    }
    pci.refs.set(refs + 1);
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_put(pci: *mut c_void) {
    let refs = unsafe { &(*pci.cast::<Pci>()).refs };
    assert!(refs.get() > 1);
    refs.set(refs.get() - 1);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void {
    unsafe { (&raw mut (*pci.cast::<Pci>()).pdev.dev).cast() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool {
    unsafe { pci.cast::<Pci>().as_ref() }.is_none_or(|pci| pci.removed.get())
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_is_runtime_kthread() -> bool {
    inspect(|state| state.runtime_kthread)
}

#[allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
pub(super) mod bindings {
    use super::*;

    pub(crate) const EIO: u32 = 5;
    pub(crate) const ESTALE: u32 = 116;
    pub(crate) const EBUSY: u32 = 16;
    pub(crate) const ENODEV: u32 = 19;
    pub(crate) const EINVAL: u32 = 22;
    pub(crate) const EOPNOTSUPP: u32 = 95;
    pub(crate) const PCI_IRQ_MSIX: u32 = 1;
    pub(crate) const PCI_IRQ_MSI: u32 = 2;
    pub(crate) const PCI_IRQ_INTX: u32 = 4;
    pub(crate) const IRQF_SHARED: usize = 1;
    pub(crate) const IRQF_NO_AUTOEN: usize = 2;

    pub(crate) type irqreturn_t = u32;
    pub(crate) mod irqreturn {
        pub const IRQ_NONE: u32 = 0;
        pub const IRQ_HANDLED: u32 = 1;
        pub const IRQ_WAKE_THREAD: u32 = 2;
    }

    #[derive(Default)]
    pub(crate) struct mutex(Cell<bool>);

    pub(crate) unsafe fn mutex_lock(lock: *mut mutex) {
        assert!(!unsafe { &*lock }.0.replace(true));
    }

    pub(crate) unsafe fn mutex_unlock(lock: *mut mutex) {
        assert!(unsafe { &*lock }.0.replace(false));
    }

    #[repr(C)]
    #[derive(Default)]
    pub(crate) struct device(u8);

    #[repr(C)]
    #[derive(Default)]
    pub(crate) struct pci_dev {
        pub(crate) dev: device,
        pub(crate) msix_cap: u8,
        pub(crate) msi_cap: u8,
        pub(crate) irq: u32,
        msix_enabled: bool,
        msi_enabled: bool,
    }

    impl pci_dev {
        pub(crate) unsafe fn msix_enabled_raw(dev: *const Self) -> u32 {
            u32::from(unsafe { (*dev).msix_enabled })
        }

        pub(crate) unsafe fn msi_enabled_raw(dev: *const Self) -> u32 {
            u32::from(unsafe { (*dev).msi_enabled })
        }
    }

    pub(crate) static mut __this_module: () = ();

    pub(crate) unsafe fn try_module_get(_: *mut ()) -> bool {
        configure(|state| {
            if !state.module_available {
                return false;
            }
            state.module_refs += 1;
            true
        })
    }

    pub(crate) unsafe fn module_put(_: *mut ()) {
        configure(|state| state.module_refs -= 1);
    }

    pub(crate) unsafe fn pci_alloc_irq_vectors_affinity(
        pdev: *mut pci_dev,
        min: u32,
        max: u32,
        flags: u32,
        _: *mut c_void,
    ) -> i32 {
        configure(|state| {
            assert!(max > 0);
            state.attempts.push(Route(flags, min, max));
            if state.fail_alloc || state.rejected_modes & flags != 0 {
                return -28;
            }
            assert_ne!(flags & state.choose_mode, 0);
            unsafe {
                (*pdev).msix_enabled = state.choose_mode == PCI_IRQ_MSIX;
                (*pdev).msi_enabled = state.choose_mode == PCI_IRQ_MSI;
            }
            state.allocated_vectors = state.vector_result;
            state.vector_result
        })
    }

    pub(crate) unsafe fn pci_free_irq_vectors(_: *mut pci_dev) {
        configure(|state| {
            assert_eq!(state.requested(), 0);
            state.allocated_vectors = 0;
        });
    }

    pub(crate) unsafe fn pci_irq_vector(_: *mut pci_dev, index: u32) -> i32 {
        100 + index as i32
    }

    pub(crate) unsafe fn pci_msix_vec_count(_: *mut pci_dev) -> i32 {
        inspect(|state| state.vector_result)
    }

    pub(crate) unsafe fn pci_intx(_: *mut pci_dev, enable: i32) {
        configure(|state| match enable {
            0 => state.intx_disabled += 1,
            1 => state.intx_enabled += 1,
            _ => unreachable!(),
        });
    }

    pub(crate) unsafe fn request_threaded_irq(
        irq: u32,
        top: Option<HandlerFn>,
        thread: Option<HandlerFn>,
        flags: usize,
        _: *const core::ffi::c_char,
        cookie: *mut c_void,
    ) -> i32 {
        configure(|state| {
            let index = (irq - 100) as usize;
            if Some(index) == state.fail_request {
                return -16;
            }
            assert!(flags & IRQF_SHARED == 0 || flags & IRQF_NO_AUTOEN == 0);
            assert!(state.handlers[index].is_none());
            state.handlers[index] = Some(Handler {
                top: top.unwrap(),
                thread: thread.unwrap(),
                cookie,
                flags,
                enabled: flags & IRQF_NO_AUTOEN == 0,
                synced: false,
            });
            0
        })
    }

    pub(crate) unsafe fn synchronize_hardirq(irq: u32) -> bool {
        configure(|state| {
            assert!(state.handlers[(irq - 100) as usize].is_some());
            state.hard_syncs += 1;
        });
        false // Model a secondary handler that has not yet returned.
    }

    pub(crate) unsafe fn disable_irq_nosync(irq: u32) {
        configure(|state| {
            let handler = state.handlers[(irq - 100) as usize].as_mut().unwrap();
            assert!(handler.enabled);
            handler.enabled = false;
            state.nosync_disables += 1;
        });
    }

    pub(crate) unsafe fn synchronize_irq(irq: u32) {
        configure(|state| {
            state.syncs += 1;
            state.handlers[(irq - 100) as usize]
                .as_mut()
                .unwrap()
                .synced = true;
        });
    }

    pub(crate) unsafe fn free_irq(irq: u32, cookie: *mut c_void) {
        configure(|state| {
            let handler = state.handlers[(irq - 100) as usize].take().unwrap();
            assert!(ptr::eq(handler.cookie, cookie) && handler.synced);
        });
    }

    pub(crate) unsafe fn enable_irq(irq: u32) {
        configure(|state| {
            let handler = state.handlers[(irq - 100) as usize].as_mut().unwrap();
            assert!(!handler.enabled);
            handler.enabled = true;
            state.enables += 1;
        });
    }

    pub(crate) unsafe fn disable_irq(irq: u32) {
        configure(|state| {
            let handler = state.handlers[(irq - 100) as usize].as_mut().unwrap();
            assert!(handler.enabled);
            handler.enabled = false;
            state.disables += 1;
        });
    }

    pub(crate) unsafe fn __printk_ratelimit(_: *const core::ffi::c_char) -> i32 {
        inspect(|state| i32::from(state.allow_warning))
    }

    pub(crate) unsafe fn _dev_warn(dev: *mut device, _: *const core::ffi::c_char, code: u32) {
        assert!(!dev.is_null());
        configure(|state| state.warning = Some(code));
    }
}
