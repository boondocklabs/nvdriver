// SPDX-License-Identifier: MIT
//! Exercise a live DRM BAR1 mapping across Linux's devices-only suspend test.
//! Build: rustc --edition=2024 -O tools/drm_bar1_suspend.rs -o target/drm-bar1-suspend
//! Run in run_vfio_guest.py with modeset=1, fbdev=0 and default sleep settings:
//! After loading the DRM modules, run from the guest initramfs. The guest's
//! virtio-9p shares can stop responding on resume. Copy the binary and
//! libgcc_s.so.1 to /tmp, cd /, detach /repo and /usr, then use
//! LD_LIBRARY_PATH=/tmp timeout -k 3 45 /tmp/drm-bar1-suspend --vfio-guest-pm-test /dev/dri/card0

#[allow(dead_code)]
mod desktop_drm_abi;
use desktop_drm_abi::*;
use std::{
    env,
    ffi::{c_int, c_long, c_ulong, c_void},
    fs::{self, File},
    io::{self, Write},
    ops::RangeInclusive,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::Path,
    ptr,
    sync::atomic::{fence, Ordering},
};

const PM_TEST: &str = "/sys/power/pm_test";
const STATE: &str = "/sys/power/state";
// Linux getrusage(2), using the native 64-bit ABI of the VFIO guest.
const RUSAGE_THREAD: c_int = 1;
#[repr(C)]
#[derive(Default)]
struct Usage {
    times: [c_long; 4],
    rss: [c_long; 4],
    minflt: c_long,
    other: [c_long; 9],
}

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn getrusage(who: c_int, usage: *mut Usage) -> c_int;
    fn getpagesize() -> c_int;
    fn mmap(
        addr: *mut c_void,
        size: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, size: usize) -> c_int;
}

fn request<T>(file: &File, command: c_ulong, value: &mut T) -> io::Result<()> {
    // SAFETY: each caller supplies the corresponding DRM UAPI structure.
    if unsafe { ioctl(file.as_raw_fd(), command, ptr::from_mut(value)) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Mapping {
    addr: *mut u8,
    size: usize,
    page: usize,
}

impl Mapping {
    fn new(file: &File, size: usize, offset: i64) -> io::Result<Self> {
        let page = unsafe { getpagesize() } as usize;
        if page < 4 || !size.is_multiple_of(page) || size == 0 {
            return Err(io::Error::other("invalid mapping length"));
        }
        let addr = unsafe {
            mmap(
                ptr::null_mut(),
                size,
                (PROT_READ | PROT_WRITE) as c_int,
                MAP_SHARED as c_int,
                file.as_raw_fd(),
                offset,
            )
        };
        if addr.addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            addr: addr.cast(),
            size,
            page,
        })
    }

    fn slots(&self) -> impl Iterator<Item = *mut u32> + '_ {
        (0..self.size)
            .step_by(self.page)
            .map(|i| self.addr.wrapping_add(i).cast())
    }

    fn write(&self, tag: u32) {
        for (i, slot) in self.slots().enumerate() {
            // SAFETY: aligned word at the start of each live shared MMIO page.
            unsafe { ptr::write_volatile(slot, tag ^ i as u32) };
        }
        fence(Ordering::SeqCst);
    }

    fn mismatches(&self, tag: u32) -> usize {
        // Count every page to force all PTEs back even if VRAM was not retained.
        self.slots()
            .enumerate()
            .filter(|&(i, slot)| {
                // SAFETY: same live MMIO word as in write(), accessed through this alias.
                unsafe { ptr::read_volatile(slot) != tag ^ i as u32 }
            })
            .count()
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { munmap(self.addr.cast(), self.size) };
    }
}

fn pci_bar1(card: &File) -> io::Result<RangeInclusive<u64>> {
    let dev = card.metadata()?.rdev();
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    let pci = fs::canonicalize(format!("/sys/dev/char/{major}:{minor}/device"))?;
    if fs::read_to_string(pci.join("vendor"))?.trim() != "0x10de" {
        return Err(io::Error::other("expected an NVIDIA PCI device"));
    }
    let resources = fs::read_to_string(pci.join("resource"))?;
    let mut fields = resources.lines().nth(1).unwrap_or("").split_whitespace();
    let mut hex = || {
        u64::from_str_radix(fields.next().unwrap_or("").trim_start_matches("0x"), 16)
            .map_err(io::Error::other)
    };
    let (start, end, flags) = (hex()?, hex()?, hex()?);
    if start == 0 || end < start || flags & 0x200 == 0 {
        return Err(io::Error::other("no memory aperture in PCI BAR1"));
    }
    Ok(start..=end)
}

// Linux pagemap treats VM_PFNMAP as a hole. Check the VMA flags instead,
// then measure the minor faults incurred by touching one word per page.
fn direct_mapping(smaps: &str, address: usize) -> bool {
    let mut selected = false;
    for line in smaps.lines() {
        if let Some(flags) = line.strip_prefix("VmFlags:") {
            if selected {
                return ["io", "pf"]
                    .iter()
                    .all(|&f| flags.split_whitespace().any(|x| x == f));
            }
        } else if let Some((start, end)) = line
            .split_whitespace()
            .next()
            .and_then(|v| v.split_once('-'))
        {
            selected = usize::from_str_radix(start, 16).is_ok_and(|lo| lo <= address)
                && usize::from_str_radix(end, 16).is_ok_and(|hi| address < hi);
        }
    }
    false
}

fn faults() -> io::Result<c_long> {
    let mut usage = Usage::default();
    // SAFETY: the kernel writes one native struct rusage to this buffer.
    if unsafe { getrusage(RUSAGE_THREAD, &mut usage) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(usage.minflt)
}

#[inline(never)]
fn measured_read(mapping: &Mapping, tag: u32) -> io::Result<(usize, c_long)> {
    let before = faults()?;
    let changed = mapping.mismatches(tag);
    Ok((changed, faults()? - before))
}

fn check_faults(first: [c_long; 2], warm: [c_long; 2], pages: usize) -> io::Result<()> {
    if first != [pages as c_long; 2] || warm != [0; 2] {
        return Err(io::Error::other(format!(
            "unexpected minor faults first={first:?} warm={warm:?} expected={pages} per alias"
        )));
    }
    Ok(())
}

fn control(path: &str, value: &str) -> io::Result<()> {
    File::options()
        .write(true)
        .open(path)?
        .write_all(value.as_bytes())
}

fn test_devices(
    mut mode: impl FnMut() -> io::Result<String>,
    mut control: impl FnMut(&str, &str) -> io::Result<()>,
) -> io::Result<()> {
    if !mode()?.split_whitespace().any(|s| s == "[none]") {
        return Err(io::Error::other("expected pm_test to be idle"));
    }
    control(PM_TEST, "devices")?;
    let suspend = (|| {
        if !mode()?.split_whitespace().any(|s| s == "[devices]") {
            return Err(io::Error::other("devices-only PM test unavailable"));
        }
        // Linux returns after device suspend and resume, before platform sleep.
        control(STATE, "freeze")
    })();
    let reset = control(PM_TEST, "none");
    suspend.map_err(|error| io::Error::other(format!("devices suspend: {error}")))?;
    reset
}

fn exercise(file: &File, info: &drm_mode_create_dumb, bar: RangeInclusive<u64>) -> io::Result<()> {
    let mut map = drm_mode_map_dumb {
        handle: info.handle,
        ..Default::default()
    };
    request(file, DRM_IOCTL_MODE_MAP_DUMB, &mut map)?;
    let size = usize::try_from(info.size).map_err(io::Error::other)?;
    let offset = i64::try_from(map.offset).map_err(io::Error::other)?;
    let a = Mapping::new(file, size, offset)?;
    let b = Mapping::new(file, size, offset)?;
    let smaps = fs::read_to_string("/proc/self/smaps")?;
    for alias in [&a, &b] {
        if !direct_mapping(&smaps, alias.addr.addr()) {
            return Err(io::Error::other("expected a direct IO PFN mapping"));
        }
    }
    let pages = size / a.page;
    let tag = 0x12ab_3400;
    a.write(tag);
    let (initial, cold) = measured_read(&b, tag)?;
    if initial != 0
        || cold != pages as c_long
        || measured_read(&a, tag)? != (0, 0)
        || measured_read(&b, tag)? != (0, 0)
    {
        return Err(io::Error::other(format!(
            "alias calibration failed mismatches={initial} faults={cold} expected={pages}"
        )));
    }
    println!(
        "BAR1 range={:#x}..={:#x} aliases=2 pages_per_alias={pages} cold={cold} warm=0",
        bar.start(),
        bar.end()
    );
    test_devices(|| fs::read_to_string(PM_TEST), control)?;

    // Default PM does not promise preservation of VRAM contents.
    let (changed, left) = measured_read(&a, tag)?;
    let (_, right) = measured_read(&b, tag)?;
    let warm = [measured_read(&a, tag)?.1, measured_read(&b, tag)?.1];
    println!(
        "BAR1 resumed faults=[{left}, {right}] warm={warm:?} old_pattern_changed_pages={changed}"
    );
    check_faults([left, right], warm, pages)?;
    for (src, dst, tag) in [(&b, &a, 0xde45_6700), (&a, &b, 0x54fe_0100)] {
        src.write(tag);
        if dst.mismatches(tag) != 0 {
            return Err(io::Error::other("post-resume alias readback failed"));
        }
    }
    println!("BAR1 refaulted pages={} mismatches=0", pages * 2);
    Ok(())
}

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let flag = args.next();
    let card = args.next().unwrap_or_default();
    if flag.as_deref() != Some("--vfio-guest-pm-test") || card.is_empty() || args.next().is_some() {
        return Err(io::Error::other(
            "usage: drm-bar1-suspend --vfio-guest-pm-test /dev/dri/card0",
        ));
    }
    // Avoid triggering any system power transition on the host.
    if fs::read_to_string("/sys/class/dmi/id/sys_vendor")?.trim() != "QEMU"
        || !fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|s| s == "rdinit=/init")
        || !Path::new("/sys/bus/pci/drivers/nvidia_rs").is_dir()
    {
        return Err(io::Error::other("requires the nvdriver VFIO test guest"));
    }
    if fs::read_to_string("/proc/mounts")?
        .lines()
        .any(|line| line.split_whitespace().nth(2) == Some("9p"))
    {
        return Err(io::Error::other(
            "detach guest 9p shares and run the probe from RAM",
        ));
    }
    let file = File::options().read(true).write(true).open(card)?;
    let bar = pci_bar1(&file)?;
    let mut info = drm_mode_create_dumb {
        width: 128,
        height: 128,
        bpp: 32,
        ..Default::default()
    };
    request(&file, DRM_IOCTL_MODE_CREATE_DUMB, &mut info)?;
    let result = exercise(&file, &info, bar);
    let mut destroy = drm_mode_destroy_dumb {
        handle: info.handle,
    };
    let cleanup = request(&file, DRM_IOCTL_MODE_DESTROY_DUMB, &mut destroy);
    result?;
    cleanup?;
    println!("BAR1 PASS held GEM aliases survived devices-only suspend");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_io_pfn_flags_on_the_correct_mapping() {
        let smaps = "1000-2000 rw-s
VmFlags: io pf
2000-3000 rw-s
VmFlags: pf
";
        assert!(direct_mapping(smaps, 0x1000));
        assert!(!direct_mapping(smaps, 0x2000));
        assert!(!direct_mapping(smaps, 0x3000));
    }

    #[test]
    fn detects_partial_invalidation_and_repeated_faults() {
        assert!(check_faults([16, 16], [0, 0], 16).is_ok());
        assert!(check_faults([16, 15], [0, 0], 16).is_err());
        assert!(check_faults([0, 16], [0, 0], 16).is_err());
        assert!(check_faults([16, 16], [1, 0], 16).is_err());
    }

    #[test]
    fn freeze_requires_confirmed_device_test_and_cleanup_runs_on_failure() {
        for selected in ["[none] devices", "none [devices]"] {
            let mut modes = ["[none] devices", selected].into_iter();
            let mut writes = Vec::new();
            let result = test_devices(
                || Ok(modes.next().unwrap().to_string()),
                |path, value| {
                    writes.push((path.to_owned(), value.to_owned()));
                    if path == STATE {
                        return Err(io::Error::from_raw_os_error(16));
                    }
                    Ok(())
                },
            );
            assert!(result.is_err());
            let actions: Vec<_> = writes
                .iter()
                .map(|(p, v)| (p.as_str(), v.as_str()))
                .collect();
            if selected == "none [devices]" {
                assert_eq!(
                    actions,
                    [(PM_TEST, "devices"), (STATE, "freeze"), (PM_TEST, "none")]
                );
            } else {
                assert_eq!(actions, [(PM_TEST, "devices"), (PM_TEST, "none")]);
            }
        }
    }
}
