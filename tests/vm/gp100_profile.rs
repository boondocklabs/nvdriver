// SPDX-License-Identifier: MIT

//! GP100 first open and DMA retirement on QEMU EDU. The register model checks
//! sequencing. It emulates neither engines nor memory, firmware or timing.

use core::{
    pin::Pin,
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
#[allow(unused_imports)] // Used by global_lock! on some kernel versions.
use kernel::sync::Mutex;
use kernel::{bindings as b, error::from_err_ptr, module_param::KernelParam, prelude::*};

use crate::{gpu_owner_native as owner, pci_adapter_native as pci};

static mut GP100: bool = false;
#[used(compiler)]
#[link_section = "__param"]
static GP100_PARAM: KernelParam = KernelParam::new(b::kernel_param {
    name: c"gp100".as_ptr().cast(),
    mod_: &raw mut b::__this_module,
    ops: &raw const b::param_ops_bool,
    perm: 0o400,
    level: -1,
    flags: 0,
    __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
        arg: (&raw mut GP100).cast(),
    },
});

#[used(compiler)]
#[link_section = ".modinfo"]
static GP100_TYPE: [u8; b"parmtype=gp100:bool\0".len()] = *b"parmtype=gp100:bool\0";

pub(crate) fn enabled() -> bool {
    // SAFETY: module load initializes the parameter before use. It is read-only thereafter.
    unsafe { AtomicBool::from_ptr(&raw mut GP100) }.load(Ordering::Relaxed)
}

// NVIDIA open-gpu-kernel-modules, Pascal GP100 dev_pmc.h and Linux v6.12
// Nouveau nvkm/subdev/mc/gp100.c, replayable fault buffer interrupt.
const PMC_INTR_EN_SET: u64 = 0x160;
const PMC_INTR_FAULT: u32 = 0x200;
// Nouveau subdev/top/gk104.c and subdev/pci/nv40.c.
const PTOP_FIRST: u64 = 0x022700;
const PTOP_LAST: u64 = 0x0227fc;
const PCI_COMMAND: u64 = 0x088000 + b::PCI_COMMAND as u64;
// Nouveau subdev/fb/{gf100,gp102}.c and subdev/acr/gm200.c.
const FLUSH_PAGE: u64 = 0x100c10;
const WPR_QUERY: u64 = 0x100cd4;
const MEMORY_SIZE: u64 = 0x100ce0;
const MEMORY_SIZE_16G: u32 = 0x209;
// Nouveau subdev/devinit/gf100.c and engine/gr/gf100.c.
const DEVINIT_STATE: u64 = 0x02240c;
const DEVINIT_DONE: u32 = 2;
const FECS_MAILBOX0: u64 = 0x409040;
const FECS_DATA: u64 = 0x409500;
const FECS_METHOD: u64 = 0x409504;
const FECS_ANSWER: u64 = 0x409800;
const FECS_DISCOVER_IMAGE_SIZE: u32 = 0x10;
// OGKM g_gpu_nvoc.h, GPU_READ_PRI_ERROR_CODE.
const PRI_ERROR: u32 = 0xbad0_0000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Write(u64, u32),
    CloseDma(u32),
}

#[derive(Clone, Copy, Debug)]
struct Step {
    action: Action,
    page: u32,
    master: bool,
}

struct Profile {
    dev: *mut b::pci_dev,
    domain: *mut b::iommu_domain,
    steps: [Step; 32],
    count: usize,
    page: u32,
    target: u64,
    page_lost: bool,
    wpr: u32,
    mem: u32,
    devinit: u32,
    stuck: bool,
    quiesce_error: i32,
}

// SAFETY: the probe holds both pointers until the owner queue has drained,
// and PROFILE serializes every use including installation and removal.
unsafe impl Send for Profile {}

static CHECKS: AtomicU32 = AtomicU32::new(0);
kernel::sync::global_lock! {
    // SAFETY: init runs during module load before registering the driver.
    unsafe(uninit) static PROFILE: Mutex<Profile> = Profile::new();
}

/// # Safety
/// Call once before registration and before any probe or DMA callback.
pub(crate) unsafe fn init() {
    // SAFETY: caller serializes module initialization.
    unsafe { PROFILE.init() };
}

macro_rules! check {
    ($condition:expr) => {{
        assert!(
            $condition,
            "NV_RS_VM_FAIL gp100_profile.rs line {}",
            line!()
        );
        CHECKS.fetch_add(1, Ordering::Relaxed);
    }};
}

impl Profile {
    const fn new() -> Self {
        Self {
            dev: ptr::null_mut(),
            domain: ptr::null_mut(),
            steps: [Step {
                action: Action::CloseDma(0),
                page: 0,
                master: false,
            }; 32],
            count: 0,
            page: 0,
            target: 0,
            page_lost: false,
            wpr: 0,
            mem: 0,
            devinit: 0,
            stuck: false,
            quiesce_error: 0,
        }
    }

    fn page_target(&self, page: u32) -> u64 {
        if self.domain.is_null() {
            return 0;
        }
        // SAFETY: the probe owns the PCI device's DMA domain while installed.
        unsafe { b::iommu_iova_to_phys(self.domain, u64::from(page) << 8) }
    }

    fn page_kept(&self) -> bool {
        self.page == 0
            || self.domain.is_null()
            || (self.target != 0 && self.page_target(self.page) == self.target)
    }

    fn command(&self) -> u32 {
        assert!(!self.dev.is_null(), "NV_RS_VM_FAIL gp100 device absent");
        let mut value = 0;
        // SAFETY: PROFILE protects the bound, probed device and the output is local.
        let rc = unsafe { b::pci_read_config_dword(self.dev, b::PCI_COMMAND as i32, &mut value) };
        assert_eq!(rc, 0, "NV_RS_VM_FAIL gp100 PCI command");
        value
    }

    fn record(&mut self, action: Action) {
        assert!(
            self.count < self.steps.len(),
            "NV_RS_VM_FAIL gp100 step overflow"
        );
        self.page_lost |= !self.page_kept();
        self.steps[self.count] = Step {
            action,
            page: self.page,
            master: self.command() & b::PCI_COMMAND_MASTER as u32 != 0,
        };
        self.count += 1;
    }

    fn expect_step(&self, from: usize, action: Action) -> usize {
        let index = (from..self.count).find(|&i| self.steps[i].action == action);
        if index.is_none() {
            pr_err!(
                "gp100 missing {:?} after {} in {:?}\n",
                action,
                from,
                &self.steps[..self.count]
            );
        }
        check!(index.is_some());
        index.unwrap_or(0)
    }

    fn expect_page(&self, index: usize) -> u32 {
        check!(
            index < self.count && matches!(self.steps[index].action, Action::Write(FLUSH_PAGE, _))
        );
        let Action::Write(_, page) = self.steps[index].action else {
            unreachable!()
        };
        check!(page != 0 && page & 15 == 0 && page < 1 << 24);
        page
    }

    fn expect_retired(&self, from: usize, page: u32) {
        let clear = self.expect_step(from, Action::Write(FLUSH_PAGE, 0));
        check!(!self.steps[clear].master);
        let close = self.expect_step(clear, Action::CloseDma(1));
        check!(self.steps[close].page == 0);
        check!(self.page_target(page) == 0);
    }

    fn expect_start(&self, from: usize) {
        let page = self.expect_page(from);
        let i = self.expect_step(from, Action::Write(WPR_QUERY, 2));
        check!(self.steps[i].master);
        let i = self.expect_step(i, Action::Write(WPR_QUERY, 3));
        let i = self.expect_step(i, Action::Write(PMC_INTR_EN_SET, PMC_INTR_FAULT));
        let i = self.expect_step(i, Action::Write(FECS_DATA, 0));
        let i = self.expect_step(i, Action::Write(FECS_METHOD, FECS_DISCOVER_IMAGE_SIZE));
        check!(self.steps[i].master && self.steps[i].page == page);
        self.expect_retired(i, page);
    }
}

pub(crate) fn read(offset: u64) -> u32 {
    let model = PROFILE.lock();
    match offset {
        // No enabled engines, populated PTOP entries or FECS replies.
        0x200 | PTOP_FIRST..=PTOP_LAST | FECS_MAILBOX0 | FECS_ANSWER => 0,
        PCI_COMMAND => {
            model.command()
                | if model.stuck {
                    b::PCI_COMMAND_MASTER as u32
                } else {
                    0
                }
        }
        FLUSH_PAGE => model.page,
        WPR_QUERY => model.wpr,
        MEMORY_SIZE => model.mem,
        DEVINIT_STATE => model.devinit,
        _ => {
            pr_warn!("gp100 unmodeled read {:#x}\n", offset);
            PRI_ERROR
        }
    }
}

pub(crate) fn write(offset: u64, value: u32) {
    let mut model = PROFILE.lock();
    match offset {
        FLUSH_PAGE => {
            // The previous target must remain reachable through this write.
            if !model.page_kept() {
                model.page_lost = true;
            }
            model.page = value;
            model.target = model.page_target(value);
        }
        WPR_QUERY => model.wpr = value,
        PMC_INTR_EN_SET | FECS_MAILBOX0 | FECS_DATA | FECS_METHOD | FECS_ANSWER => {}
        _ => panic!("NV_RS_VM_FAIL gp100 unmodeled write {value:#x} to {offset:#x}"),
    }
    model.record(Action::Write(offset, value));
}

pub(crate) fn quiesce_error() -> i32 {
    PROFILE.lock().quiesce_error
}

#[no_mangle]
pub extern "Rust" fn vm_gp100_dma_closed(count: u32) {
    if enabled() {
        PROFILE.lock().record(Action::CloseDma(count));
    }
}

fn open(node: &[u8; 64]) -> i32 {
    PROFILE.lock().count = 0;
    // SAFETY: scnprintf always terminates the probe's 64-byte path.
    let file = unsafe { b::filp_open(node.as_ptr().cast(), b::O_RDONLY as i32, 0) };
    match from_err_ptr(file) {
        Ok(file) => {
            // SAFETY: release the single reference acquired by filp_open.
            unsafe { b::filp_close(file, ptr::null_mut()) };
            0
        }
        Err(error) => error.to_errno(),
    }
}

unsafe fn power_usage(_pdev: *mut b::pci_dev) -> i32 {
    #[cfg(CONFIG_PM)]
    {
        use core::sync::atomic::AtomicI32;
        // SAFETY: the PCI core retains its embedded device for the entire probe.
        unsafe { AtomicI32::from_ptr(&raw mut (*_pdev).dev.power.usage_count.counter) }
            .load(Ordering::Relaxed)
    }
    #[cfg(not(CONFIG_PM))]
    {
        0
    }
}

/// # Safety
/// The EDU PCI driver owns this single matched device throughout probe.
pub(crate) unsafe fn run(pdev: *mut b::pci_dev) {
    let info = owner::ProbeInfo {
        vendor: 0x10de,
        device: 0x15f8,
        subvendor: 0x10de,
        subdevice: 0,
        boot0: 0x130000a1,
        boot1: 0,
        boot42: 0x13000000,
    };
    let mut lease = ptr::null_mut();
    let mut gpu = ptr::null_mut();
    let mut node = [0u8; 64];
    // SAFETY: PCI retains the device and domain through the callback.
    let domain = unsafe { b::iommu_get_domain_for_dev(&raw mut (*pdev).dev) };
    let translated = !domain.is_null()
        && matches!(
            unsafe { (*domain).type_ },
            b::IOMMU_DOMAIN_DMA | b::IOMMU_DOMAIN_DMA_FQ
        );
    {
        let mut model = PROFILE.lock();
        assert!(model.dev.is_null(), "NV_RS_VM_FAIL gp100 duplicate probe");
        model.dev = pdev;
        if translated {
            model.domain = domain;
        }
    }
    CHECKS.store(0, Ordering::Relaxed);
    // SAFETY: the extra lease reference keeps PCI live after GPU removal.
    // gpu takes the original reference on creation and owns it until removal.
    let usage = unsafe {
        check!(pci::nv_rs_pci_open(pdev.cast(), &mut lease) == 0);
        check!(owner::nv_rs_gpu_owner_queue_init() == 0);
        check!(pci::nv_rs_pci_get(lease));
        check!(owner::nv_rs_gpu_owner_create(lease, &info, &mut gpu) == 0);
        check!(owner::nv_rs_gpu_owner_register_open(gpu) == 0);
        let dev = &(*pdev).dev;
        let name = if dev.init_name.is_null() {
            dev.kobj.name
        } else {
            dev.init_name
        };
        b::scnprintf(
            node.as_mut_ptr().cast(),
            node.len(),
            c"/dev/nvidia-rs-%s".as_ptr().cast(),
            name,
        );
        power_usage(pdev)
    };

    for mem in [0, MEMORY_SIZE_16G] {
        PROFILE.lock().mem = mem;
        check!(open(&node) == -(b::EIO as i32));
        let model = PROFILE.lock();
        let page = model.expect_page(0);
        check!(model.count == 3);
        model.expect_retired(1, page);
    }
    PROFILE.lock().devinit = DEVINIT_DONE;
    for _ in 0..2 {
        check!(open(&node) == 0);
        PROFILE.lock().expect_start(0);
    }

    // Retain a potentially writable page first on a stuck readback, then
    // through a pending-transaction timeout during the next attempt.
    PROFILE.lock().stuck = true;
    check!(open(&node) == -(b::EIO as i32));
    let page = {
        let mut model = PROFILE.lock();
        let page = model.expect_page(0);
        check!(matches!(
            model.steps[model.count - 1].action,
            Action::Write(FECS_METHOD, _)
        ));
        check!(model.page == page && model.page_kept());
        model.stuck = false;
        model.quiesce_error = -(b::ETIMEDOUT as i32);
        page
    };
    check!(open(&node) == -(b::ETIMEDOUT as i32));
    {
        let mut model = PROFILE.lock();
        check!(model.count == 0);
        check!(model.page == page && model.page_kept());
        model.quiesce_error = 0;
    }
    check!(open(&node) == 0);
    {
        let model = PROFILE.lock();
        check!(model.count > 2 && matches!(model.steps[1].action, Action::CloseDma(_)));
        model.expect_retired(0, page);
        model.expect_start(2);
        check!(!model.page_lost);
    }

    // EDU releases PM references synchronously on first-open completion.
    // SAFETY: removal consumes gpu. Its extra PCI reference permits checking
    // revocation, then dropping the lease after all owner work has drained.
    unsafe {
        check!(power_usage(pdev) == usage);
        owner::nv_rs_gpu_owner_remove(gpu);
        check!(open(&node) == -(b::ENOENT as i32));
        let mut value = 0;
        check!(pci::bars::nv_rs_pci_read32(lease, FLUSH_PAGE, &mut value) == -(b::ENODEV as i32));
        check!(pci::bars::nv_rs_pci_write32(lease, FLUSH_PAGE, 1) == -(b::ENODEV as i32));
        {
            let model = PROFILE.lock();
            check!(model.count == 0 && model.page == 0);
        }
        owner::nv_rs_gpu_owner_queue_destroy();
        check!(owner::nv_rs_gpu_owner_pending() == 0);
        pci::nv_rs_pci_mark_removed(lease);
        pci::nv_rs_pci_put(lease);
    }
    *PROFILE.lock() = Profile::new();
    pr_info!(
        "NV_RS_VM_GP100_PASS {{\"checks\":{},\"iommu_dma_domain\":{},\"gpu_parity\":false}}\n",
        CHECKS.load(Ordering::Relaxed),
        translated
    );
}
