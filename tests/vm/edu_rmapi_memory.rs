// SPDX-License-Identifier: MIT

//! Guest RMAPI backing checks using Linux cache and IOMMU state.

use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use kernel::{
    bindings as b,
    prelude::*,
    uaccess::{UserPtr, UserSlice},
};

const __LOG_PREFIX: &[u8] = b"nv_rs_edu_test\0";
const PAGES: usize = 16;
const PAGE_SIZE: usize = b::PAGE_SIZE;
const BYTES: usize = PAGES * PAGE_SIZE;
const CACHE_PAT: usize = 1 << b::_PAGE_BIT_PAT;
const CACHE_PAT_LARGE: usize = 1 << b::_PAGE_BIT_PAT_LARGE;
const PAT_SHIFT: u32 = b::_PAGE_BIT_PAT_LARGE - b::_PAGE_BIT_PAT;
const CACHE_MASK: usize = CACHE_PAT | (1 << b::_PAGE_BIT_PWT) | (1 << b::_PAGE_BIT_PCD);
const EIO: i32 = -(b::EIO as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const EPROTO: i32 = -(b::EPROTO as i32);
const ERANGE: i32 = -(b::ERANGE as i32);

unsafe extern "C" {
    fn nv_rs_rmapi_os_alloc_pages(
        count: u64,
        page: u64,
        contiguous: bool,
        cache: u32,
        token: *mut u64,
    ) -> u32;
    fn nv_rs_rmapi_os_free_pages(token: u64);
    fn nv_rs_rmapi_os_page_phys(token: u64, index: u64, phys: *mut u64) -> u32;
    fn nv_rs_rmapi_os_page_dma(gpu_id: u32, token: u64, index: u64, dma: *mut u64) -> u32;
    fn nv_rs_rmapi_os_kernel_write(gpu_id: u32, token: u64, offset: u64, data: *const u8, len: usize) -> u32;
    fn nv_rs_rmapi_os_lock_user_pages(
        address: u64,
        count: u64,
        writable: bool,
        token: *mut u64,
    ) -> u32;
    fn nv_rs_rmapi_os_unlock_user_pages(token: u64);
}

// Inspect Linux's actual page tables, independent of the RMAPI mapping code.
unsafe fn pte_cache_is(address: usize, mode: b::page_cache_mode) -> bool {
    let mut level = 0;
    let entry = unsafe { b::lookup_address(address, &mut level) };
    if entry.is_null() {
        return false;
    }
    let value = unsafe { ptr::read_volatile(&raw const (*entry).pte) } as usize;
    let value = if level > b::pg_level_PG_LEVEL_4K {
        (value & !(CACHE_PAT | CACHE_PAT_LARGE)) | ((value & CACHE_PAT_LARGE) >> PAT_SHIFT)
    } else {
        value
    };
    value & CACHE_MASK == unsafe { b::cachemode2protval(mode) } & CACHE_MASK
}

unsafe fn page_cache_is(phys: u64, uncached: bool) -> bool {
    let mode = if uncached {
        b::page_cache_mode__PAGE_CACHE_MODE_UC_MINUS
    } else {
        b::page_cache_mode__PAGE_CACHE_MODE_WB
    };
    let linear_map = unsafe { ptr::read_volatile(&raw const b::page_offset_base) };
    let address = linear_map + (phys as usize & !(PAGE_SIZE - 1));
    unsafe { pte_cache_is(address, mode) }
}

unsafe fn sysmem_check(device: *mut b::device, gpu_id: u32, cache: u32) -> i32 {
    let mut token = 0;
    let mut first = 0;
    let mut phys = [0; PAGES];
    let mut status = unsafe {
        let domain = b::iommu_get_domain_for_dev(device);
        let translated = !domain.is_null()
            && matches!(
                (*domain).type_,
                b::IOMMU_DOMAIN_DMA | b::IOMMU_DOMAIN_DMA_FQ
            );
        (|| {
            if nv_rs_rmapi_os_alloc_pages(PAGES as u64, PAGE_SIZE as u64, false, cache, &mut token)
                != 0
            {
                return Err(ENOMEM);
            }
            // Force the kernel vmap before reading the DMA and PTE state.
            if nv_rs_rmapi_os_kernel_write(gpu_id, token, (15 * PAGE_SIZE + 7) as u64, &0x5a, 1) != 0 {
                return Err(EIO);
            }
            for (index, phys) in phys.iter_mut().enumerate() {
                let mut dma = 0;
                if nv_rs_rmapi_os_page_dma(gpu_id, token, index as u64, &mut dma) != 0
                    || nv_rs_rmapi_os_page_phys(token, index as u64, phys) != 0
                {
                    return Err(EIO);
                }
                if index == 0 {
                    first = dma;
                }
                let expected = if translated {
                    first + (index * PAGE_SIZE) as u64
                } else {
                    *phys
                };
                if dma != expected {
                    return Err(ERANGE);
                }
                if !page_cache_is(*phys, cache != 0) {
                    return Err(EPROTO);
                }
            }
            Ok(())
        })()
    };

    if token != 0 {
        unsafe { nv_rs_rmapi_os_free_pages(token) };
    }
    // After release, inspect only page table entries, never the freed memory.
    if status.is_ok()
        && phys
            .iter()
            .any(|&phys| !unsafe { page_cache_is(phys, false) })
    {
        status = Err(EPROTO);
    }
    status_with_log(status, "system memory", cache)
}

fn status_with_log(status: core::result::Result<(), i32>, test: &str, cache: u32) -> i32 {
    match status {
        Ok(()) => 0,
        Err(error) => {
            pr_err!(
                "NV_RS_VM_FAIL rmapi {} (cache type {}): {}\n",
                test,
                cache,
                error
            );
            error
        }
    }
}

unsafe fn anonymous_pin_check() -> i32 {
    // Linux mmap flags for a writable anonymous mapping in the insmod task.
    const READ_WRITE: usize = 3;
    const PRIVATE_ANONYMOUS: usize = 0x02 | 0x20;
    let user = unsafe { b::vm_mmap(ptr::null_mut(), 0, BYTES, READ_WRITE, PRIVATE_ANONYMOUS, 0) };
    if (user as isize) < 0 {
        return status_with_log(Err(user as i32), "pinned user pages mmap", 0);
    }

    let mut token = 0;
    let mut status = unsafe {
        (|| {
            if nv_rs_rmapi_os_lock_user_pages(user as u64, PAGES as u64, true, &mut token) != 0 {
                return Err(ENOMEM);
            }
            let offset = 9 * PAGE_SIZE + 1;
            if nv_rs_rmapi_os_kernel_write(0, token, offset as u64, &0x3c, 1) != 0 {
                return Err(EIO);
            }
            let mut reader = UserSlice::new(UserPtr::from_addr(user + offset), 1).reader();
            if reader.read::<u8>() != Ok(0x3c) {
                return Err(EPROTO);
            }
            Ok(())
        })()
    };

    if token != 0 {
        unsafe { nv_rs_rmapi_os_unlock_user_pages(token) };
    }
    token = 0;
    unsafe { b::vm_munmap(user, BYTES) };

    if status.is_ok()
        && unsafe { nv_rs_rmapi_os_lock_user_pages(user as u64, PAGES as u64, true, &mut token) }
            != 0x1e
    {
        status = Err(-(b::EFAULT as i32));
    }
    if token != 0 {
        unsafe { nv_rs_rmapi_os_unlock_user_pages(token) };
    }
    status_with_log(status, "pinned user pages", 0)
}

const UC: b::page_cache_mode = b::page_cache_mode__PAGE_CACHE_MODE_UC;
const UC_MINUS: b::page_cache_mode = b::page_cache_mode__PAGE_CACHE_MODE_UC_MINUS;
const WC: b::page_cache_mode = b::page_cache_mode__PAGE_CACHE_MODE_WC;
const EINVAL: i32 = -(b::EINVAL as i32);
const EFAULT: i32 = -(b::EFAULT as i32);
const EBADE: i32 = -(b::EBADE as i32);
const ESTALE: i32 = -(b::ESTALE as i32);
const EUCLEAN: i32 = -(b::EUCLEAN as i32);

// The guest links the RMAPI kernel adapter as a separate Rust crate.
unsafe extern "Rust" {
    fn nv_rs_rmapi_os_alloc_gtt(gpu_id: u32, count: u64) -> core::result::Result<u64, u32>;
    fn nv_rs_rmapi_gtt_coherent(gpu_id: u32, token: u64) -> bool;
    fn nv_rs_rmapi_os_add_context_edu(
        fd: i32,
        protection: u32,
        token: u64,
        page: u64,
        cache: u32,
        length: u64,
    ) -> u32;
}

unsafe extern "C" {
    fn nv_rs_rmapi_os_kernel_map(token: u64, size: u64) -> u32;
    fn nv_rs_rmapi_os_kernel_address(token: u64) -> *mut c_void;
    fn nv_rs_rmapi_os_pinned_sources(token: u64, source: u64, hits: *mut u64) -> u64;
}

type Check<T = ()> = core::result::Result<T, i32>;

fn expect(condition: bool, error: i32) -> Check {
    if condition {
        Ok(())
    } else {
        Err(error)
    }
}

struct Files<const N: usize> {
    nodes: [*mut b::file; N],
    fds: [i32; N],
}

impl<const N: usize> Files<N> {
    fn open() -> Check<Self> {
        const O_RDWR: i32 = 2;
        const O_CLOEXEC: u32 = 0x80000;
        let mut files = Self {
            nodes: [ptr::null_mut(); N],
            fds: [-1; N],
        };
        for (node, fd) in files.nodes.iter_mut().zip(files.fds.iter_mut()) {
            let raw = kernel::error::from_err_ptr(unsafe {
                b::filp_open(c"/dev/nvidia-rs-rmapi-ctl".as_ptr().cast(), O_RDWR, 0)
            })
            .map_err(kernel::error::Error::to_errno)?;
            *node = raw;
            *fd = unsafe { b::get_unused_fd_flags(O_CLOEXEC) };
            if *fd < 0 {
                return Err(*fd);
            }
            unsafe { b::fd_install(*fd as u32, b::get_file(raw)) };
        }
        Ok(files)
    }

    fn context(&self, index: usize, token: u64, page: u64, cache: u32) -> Check {
        let length = (PAGES as u64).checked_sub(page).ok_or(EINVAL)? * PAGE_SIZE as u64;
        expect(
            // SAFETY: the fixture owns the open fd and all its 16-page allocations.
            unsafe {
                nv_rs_rmapi_os_add_context_edu(self.fds[index], 3, token, page, cache, length)
            } == 0,
            EINVAL,
        )
    }
}

impl<const N: usize> Drop for Files<N> {
    fn drop(&mut self) {
        for fd in self.fds.into_iter().filter(|&fd| fd >= 0) {
            unsafe { b::close_fd(fd as u32) };
        }
        for node in self.nodes.into_iter().filter(|node| !node.is_null()) {
            // The cache lifetime checks depend on synchronous final release
            // from the insmod task, supported since Linux 6.6.
            #[cfg(nv_rs_vm_sync_fput)]
            unsafe {
                b::__fput_sync(node)
            };
            #[cfg(not(nv_rs_vm_sync_fput))]
            unsafe {
                b::fput(node)
            };
        }
    }
}

struct UserMapping {
    address: usize,
    length: usize,
}

impl UserMapping {
    const READ_WRITE: usize = 3;
    const SHARED: usize = 1;

    fn new(file: *mut b::file, length: usize, flags: usize) -> Check<Self> {
        let address = unsafe { b::vm_mmap(file, 0, length, Self::READ_WRITE, flags, 0) };
        if (address as isize) < 0 {
            return Err(address as i32);
        }
        Ok(Self { address, length })
    }

    fn anonymous(pages: usize) -> Check<Self> {
        const PRIVATE_ANONYMOUS: usize = 0x02 | 0x20;
        Self::new(ptr::null_mut(), pages * PAGE_SIZE, PRIVATE_ANONYMOUS)
    }

    fn map_fixed(&self, file: *mut b::file, first: usize, pages: usize) -> Check {
        const FIXED: usize = 0x10;
        let address = self.address + first * PAGE_SIZE;
        let mapped = unsafe {
            b::vm_mmap(
                file,
                address,
                pages * PAGE_SIZE,
                Self::READ_WRITE,
                Self::SHARED | FIXED,
                0,
            )
        };
        if (mapped as isize) < 0 {
            return Err(mapped as i32);
        }
        expect(mapped == address, EFAULT)
    }

    fn at(&self, page: usize) -> usize {
        self.address + page * PAGE_SIZE
    }
}

impl Drop for UserMapping {
    fn drop(&mut self) {
        unsafe { b::vm_munmap(self.address, self.length) };
    }
}

struct SystemAllocation(u64);

impl SystemAllocation {
    fn gtt(gpu_id: u32, pages: u64) -> core::result::Result<Self, u32> {
        // SAFETY: the fixture keeps its GPU registered until this allocation drops.
        unsafe { nv_rs_rmapi_os_alloc_gtt(gpu_id, pages) }.map(Self)
    }

    fn new(cache: u32) -> Check<Self> {
        let mut allocation = Self(0);
        expect(
            unsafe {
                nv_rs_rmapi_os_alloc_pages(
                    PAGES as u64,
                    PAGE_SIZE as u64,
                    false,
                    cache,
                    &mut allocation.0,
                )
            } == 0,
            ENOMEM,
        )?;
        Ok(allocation)
    }

    fn physical_pages(&self) -> Check<[u64; PAGES]> {
        let mut pages = [0; PAGES];
        for (index, page) in pages.iter_mut().enumerate() {
            expect(
                unsafe { nv_rs_rmapi_os_page_phys(self.0, index as u64, page) } == 0,
                EPROTO,
            )?;
        }
        Ok(pages)
    }
}

impl Drop for SystemAllocation {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { nv_rs_rmapi_os_free_pages(self.0) };
        }
    }
}

/// Exhaust the guest's 1 MiB spill budget across two records. The final page
/// must have a DMA address and the charge must follow the record lifetime.
fn check_gtt(gpu_id: u32) -> Check {
    let half = (0x80000 / PAGE_SIZE) as u64;
    let first = SystemAllocation::gtt(gpu_id, half).map_err(|_| ENOMEM)?;
    let second = SystemAllocation::gtt(gpu_id, half).map_err(|_| ENOMEM)?;
    let mut dma = 0;
    // SAFETY: second owns this record and the fixture keeps the GPU live.
    expect(
        unsafe {
            nv_rs_rmapi_os_page_dma(gpu_id, second.0, half - 1, &mut dma) == 0
                && nv_rs_rmapi_gtt_coherent(gpu_id, second.0)
        },
        EIO,
    )?;
    expect(
        matches!(SystemAllocation::gtt(gpu_id, 1), Err(0x51)),
        EINVAL,
    )?;
    let retired = first.0;
    drop(first);
    // SAFETY: the registry lookup accepts an absent token and never dereferences it.
    expect(
        !unsafe { nv_rs_rmapi_gtt_coherent(gpu_id, retired) },
        EINVAL,
    )?;
    let _replacement = SystemAllocation::gtt(gpu_id, half).map_err(|_| ENOMEM)?;
    Ok(())
}

struct Pinned(u64);

impl Pinned {
    fn new(address: usize, count: usize) -> Check<Self> {
        let mut pin = Self(0);
        expect(pin.pin(address, count) == 0, ENOMEM)?;
        Ok(pin)
    }

    fn pin(&mut self, address: usize, pages: usize) -> u32 {
        unsafe { nv_rs_rmapi_os_lock_user_pages(address as u64, pages as u64, true, &mut self.0) }
    }

    fn expect_rejected(address: usize, pages: usize) -> Check {
        let mut pin = Self(0);
        expect(pin.pin(address, pages) == 0x1e, EBADE)
    }

    fn holds_once(&self, source: u64, record: u32) -> Check {
        let mut hits = 0;
        let held = unsafe { nv_rs_rmapi_os_pinned_sources(self.0, source, &mut hits) };
        if held == 1 && hits == 1 {
            return Ok(());
        }
        pr_err!("NV_RS_VM_FAIL rmapi pinned split mapping: record {} holds {} entries, {} of them the source\n", record, held, hits);
        Err(EBADE)
    }
}

impl Drop for Pinned {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { nv_rs_rmapi_os_unlock_user_pages(self.0) };
        }
    }
}

fn with_vmas<T>(check: impl FnOnce(*mut b::mm_struct) -> T) -> T {
    // insmod supplies the userspace address space for the duration of this check.
    let task = kernel::current!();
    unsafe {
        let mm = (*task.as_ptr()).mm;
        b::mmap_read_lock(mm);
        let value = check(mm);
        b::mmap_read_unlock(mm);
        value
    }
}

fn user_cache_is(address: usize, mode: b::page_cache_mode) -> bool {
    with_vmas(|mm| unsafe {
        let area = b::find_vma(mm, address);
        !area.is_null()
            && (*area).__bindgen_anon_1.__bindgen_anon_1.vm_start <= address
            && (*area).vm_page_prot.pgprot & CACHE_MASK == b::cachemode2protval(mode) & CACHE_MASK
    })
}

fn split_at(address: usize) -> bool {
    with_vmas(|mm| unsafe {
        let low = b::find_vma(mm, address - 1);
        let high = b::find_vma(mm, address);
        !low.is_null()
            && !high.is_null()
            && low != high
            && (*low).__bindgen_anon_1.__bindgen_anon_1.vm_end == address
            && (*high).__bindgen_anon_1.__bindgen_anon_1.vm_start == address
            && (*low).vm_ops == (*high).vm_ops
            && !(*low).vm_private_data.is_null()
            && (*low).vm_private_data == (*high).vm_private_data
    })
}

fn kernel_cache_is(token: u64, mode: b::page_cache_mode) -> bool {
    let address = unsafe { nv_rs_rmapi_os_kernel_address(token) }.addr();
    address != 0 && (0..PAGES).all(|page| unsafe { pte_cache_is(address + page * PAGE_SIZE, mode) })
}

fn direct_cache_is(pages: &[u64; PAGES], uncached: bool) -> bool {
    pages
        .iter()
        .all(|&phys| unsafe { page_cache_is(phys, uncached) })
}

fn write_byte(token: u64, offset: usize, byte: u8) -> Check {
    expect(
        unsafe { nv_rs_rmapi_os_kernel_write(0, token, offset as u64, &byte, 1) } == 0,
        EIO,
    )
}

fn user_byte_is(address: usize, value: u8) -> Check {
    let mut reader = UserSlice::new(UserPtr::from_addr(address), 1).reader();
    expect(reader.read::<u8>() == Ok(value), EPROTO)
}

fn check_memtype(cache: u32) -> Check {
    let (mode, other_mode, kernel_mode, other_cache) = if cache == 2 {
        (WC, UC_MINUS, WC, 1)
    } else {
        (UC_MINUS, WC, UC, 2)
    };
    let files = Files::<3>::open()?;
    let source = SystemAllocation::new(cache)?;
    let other = SystemAllocation::new(other_cache)?;
    let phys = source.physical_pages()?;
    let other_phys = other.physical_pages()?;
    expect(
        direct_cache_is(&phys, true) && direct_cache_is(&other_phys, true),
        EPROTO,
    )?;
    expect(
        unsafe { nv_rs_rmapi_os_kernel_map(source.0, BYTES as u64) } == 0,
        ENOMEM,
    )?;
    expect(kernel_cache_is(source.0, UC), -(b::EBADMSG as i32))?;

    files.context(0, source.0, 0, cache)?;
    files.context(1, other.0, 0, other_cache)?;
    let base = UserMapping::anonymous(48)?;
    base.map_fixed(files.nodes[0], 16, PAGES)?;
    base.map_fixed(files.nodes[1], 32, PAGES)?;
    expect(
        user_cache_is(base.at(16), mode) && user_cache_is(base.at(32), other_mode),
        -(b::EMEDIUMTYPE as i32),
    )?;

    for (first, pages) in [(15, 2), (31, 2), (16, 32), (0, 48)] {
        Pinned::expect_rejected(base.at(first), pages)?;
    }
    let pin = Pinned::new(base.at(16), PAGES)?;
    write_byte(pin.0, 3 * PAGE_SIZE + 5, 0xa5)?;
    expect(kernel_cache_is(pin.0, kernel_mode), -(b::EBADSLT as i32))?;
    files.context(2, pin.0, 0, cache)?;
    let record = UserMapping::new(files.nodes[2], BYTES, UserMapping::SHARED)?;
    expect(user_cache_is(record.address, mode), -(b::EBADRQC as i32))?;
    user_byte_is(base.at(19) + 5, 0xa5)?;
    user_byte_is(record.at(3) + 5, 0xa5)?;
    let again = Pinned::new(record.address, PAGES)?;
    expect(
        unsafe { nv_rs_rmapi_os_kernel_map(again.0, BYTES as u64) } == 0,
        ENOMEM,
    )?;
    expect(kernel_cache_is(again.0, kernel_mode), -(b::EBADSLT as i32))?;

    // Leave just the first pin alive after both source objects and VMAs go.
    drop(again);
    drop(record);
    drop(source);
    drop(other);
    drop(base);
    drop(files);
    if cfg!(nv_rs_vm_sync_fput) {
        expect(direct_cache_is(&other_phys, false), EUCLEAN)?;
        expect(direct_cache_is(&phys, true), ESTALE)?;
        write_byte(pin.0, 15 * PAGE_SIZE, 0xa5)?;
        drop(pin);
        expect(direct_cache_is(&phys, false), EPROTO)?;
    } else {
        pr_info!("NV_RS_VM_NOTE rmapi pinned mapping (cache type {}): lifetime half skipped before 6.6\n", cache);
    }
    Ok(())
}

fn check_split_pin() -> Check {
    let files = Files::<4>::open()?;
    let source = SystemAllocation::new(1)?;
    let phys = source.physical_pages()?;
    files.context(0, source.0, 0, 1)?;
    files.context(1, source.0, 8, 1)?;
    let base = UserMapping::anonymous(32)?;
    base.map_fixed(files.nodes[0], 0, PAGES)?;
    base.map_fixed(files.nodes[1], 8, 8)?;
    expect(split_at(base.at(8)), -(b::ENOTUNIQ as i32))?;
    let first = Pinned::new(base.address, PAGES)?;
    first.holds_once(source.0, 1)?;

    // Map the pin above the source, split it the same way, then pin its VMAs.
    files.context(2, first.0, 0, 1)?;
    files.context(3, first.0, 8, 1)?;
    base.map_fixed(files.nodes[2], 16, PAGES)?;
    base.map_fixed(files.nodes[3], 24, 8)?;
    expect(split_at(base.at(24)), -(b::ENOTUNIQ as i32))?;
    let second = Pinned::new(base.at(16), PAGES)?;
    second.holds_once(source.0, 2)?;
    let third = Pinned::new(base.address, 32)?;
    third.holds_once(source.0, 3)?;

    // Page 20 of the combined range aliases page 4 of the source.
    write_byte(third.0, 20 * PAGE_SIZE + 3, 0x6b)?;
    user_byte_is(base.at(4) + 3, 0x6b)?;
    user_byte_is(base.at(20) + 3, 0x6b)?;
    drop(third);
    drop(second);
    drop(source);
    drop(base);
    drop(files);
    if cfg!(nv_rs_vm_sync_fput) {
        expect(direct_cache_is(&phys, true), ESTALE)?;
        drop(first);
        expect(direct_cache_is(&phys, false), EUCLEAN)?;
    } else {
        pr_info!("NV_RS_VM_NOTE rmapi pinned split mapping: lifetime half skipped before 6.6\n");
    }
    Ok(())
}

fn user_pages_memtype_check(cache: u32) -> i32 {
    status_with_log(check_memtype(cache), "pinned mapping", cache)
}

fn user_pages_split_check() -> i32 {
    status_with_log(check_split_pin(), "pinned split mapping", 0)
}

type RegisterRead = unsafe extern "C" fn(*mut c_void, u64, *mut u32) -> i32;
type RegisterRelease = unsafe extern "C" fn(*mut c_void);

static FIXTURE_GPU: AtomicPtr<b::pci_dev> = AtomicPtr::new(ptr::null_mut());

unsafe extern "C" {
    fn nv_rs_rmapi_node_init() -> i32;
    fn nv_rs_rmapi_node_exit();
    fn nv_rs_rmapi_node_gpu_add(pdev: *mut b::pci_dev, boot0: u32) -> i32;
    fn nv_rs_rmapi_node_gpu_remove(pdev: *mut b::pci_dev);
    fn nv_rs_rmapi_node_gpu_reader(
        pdev: *mut b::pci_dev,
        read: Option<RegisterRead>,
        release: Option<RegisterRelease>,
        cookie: *mut c_void,
    ) -> i32;
    fn vm_rmapi_read32(cookie: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn vm_uvm_dma_ledger_check(device: *mut b::device, gpu_id: u32) -> i32;
    fn vm_hwmon_start(device: *mut c_void, gpu_id: u32) -> i32;
    fn nv_rs_hwmon_unregister_dev(device: *mut c_void);
}

struct RegisteredFixture {
    pdev: *mut b::pci_dev,
    registered: bool,
    hwmon: bool,
}

impl Drop for RegisteredFixture {
    fn drop(&mut self) {
        unsafe {
            if !self.pdev.is_null() {
                if self.hwmon {
                    nv_rs_hwmon_unregister_dev((&raw mut (*self.pdev).dev).cast());
                }
                if self.registered {
                    nv_rs_rmapi_node_gpu_remove(self.pdev);
                }
                b::pci_dev_put(self.pdev);
            }
            nv_rs_rmapi_node_exit();
        }
    }
}

fn linux_status(status: i32) -> Check {
    if status == 0 {
        Ok(())
    } else {
        Err(status)
    }
}

unsafe fn fixture_gpu_id(pdev: *mut b::pci_dev) -> u32 {
    let bus = unsafe { (*pdev).bus };
    // The EDU harness builds for x86-64. pci_domain_nr reads x86 pci_sysdata.
    #[cfg(CONFIG_PCI_DOMAINS)]
    let domain = unsafe { (*(*bus).sysdata.cast::<b::pci_sysdata>()).domain as u32 };
    #[cfg(not(CONFIG_PCI_DOMAINS))]
    let domain = 0u32;
    unsafe {
        ((domain & 0xffff) << 16) | (u32::from((*bus).number) << 8) | (((*pdev).devfn >> 3) & 0x1f)
    }
}

unsafe fn start_fixture() -> Check {
    unsafe {
        linux_status(nv_rs_rmapi_node_init())?;
        let pdev = b::pci_get_device(0x1234, 0x11e8, ptr::null_mut());
        let mut fixture = RegisteredFixture {
            pdev,
            registered: false,
            hwmon: false,
        };
        expect(!pdev.is_null(), -(b::ENODEV as i32))?;
        let minor = nv_rs_rmapi_node_gpu_add(pdev, 0x140000a1);
        if minor != 0 {
            return Err(if minor < 0 { minor } else { EINVAL });
        }
        fixture.registered = true;

        let device = &raw mut (*pdev).dev;
        let gpu_id = fixture_gpu_id(pdev);
        linux_status(vm_uvm_dma_ledger_check(device, gpu_id))?;
        linux_status(nv_rs_rmapi_node_gpu_reader(
            pdev,
            Some(vm_rmapi_read32),
            None,
            ptr::null_mut(),
        ))?;
        linux_status(sysmem_check(device, gpu_id, 0))?;
        linux_status(status_with_log(check_gtt(gpu_id), "GTT cap and release", 0))?;
        pr_info!("NV_RS_VM_GTT_PASS\n");
        // rmapi_mmap maps RAM with vm_insert_page, one page per call.
        pr_info!("NV_RS_VM_PAGE_BATCH_CAPABILITY 0\n");
        linux_status(sysmem_check(device, gpu_id, 2))?;
        linux_status(anonymous_pin_check())?;
        linux_status(user_pages_memtype_check(1))?;
        linux_status(user_pages_memtype_check(2))?;
        linux_status(user_pages_split_check())?;
        linux_status(vm_hwmon_start(device.cast(), gpu_id))?;
        fixture.hwmon = true;

        // Module init and exit serialize the start/stop pair.
        FIXTURE_GPU.store(fixture.pdev, Ordering::Release);
        core::mem::forget(fixture);
        Ok(())
    }
}

#[no_mangle]
unsafe extern "C" fn vm_rmapi_start() -> i32 {
    unsafe { start_fixture() }.err().unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn vm_rmapi_stop() {
    let pdev = FIXTURE_GPU.swap(ptr::null_mut(), Ordering::AcqRel);
    if !pdev.is_null() {
        drop(RegisteredFixture {
            pdev,
            registered: true,
            hwmon: true,
        });
    }
}
