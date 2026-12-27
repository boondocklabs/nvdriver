// SPDX-License-Identifier: MIT
//! Vulkan 1.4 DRM hardware smoke test with transfer, compute and color/depth readback.
//! Usage: vulkan_smoke [--no-kms] [/dev/dri/NODE]
//! Build: rustc --edition=2024 -O tools/vm/vulkan_smoke.rs -o target/vk/vulkan_smoke

#[allow(dead_code)]
#[path = "../desktop_drm_abi.rs"]
mod drm;
mod vulkan_abi;

use std::{
    env,
    ffi::{c_int, c_ulong, c_void},
    fs::{File, OpenOptions},
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    process::ExitCode,
    ptr::{null, null_mut},
};
use vulkan_abi::*;

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

fn open_nvidia_node(path: &Path) -> Option<File> {
    let file = OpenOptions::new().read(true).write(true).open(path).ok()?;
    let (mut name, mut date, mut desc) = ([0i8; 64], [0i8; 64], [0i8; 128]);
    let mut version = drm::drm_version {
        name_len: 63,
        name: name.as_mut_ptr().cast(),
        date_len: 63,
        date: date.as_mut_ptr().cast(),
        desc_len: 127,
        desc: desc.as_mut_ptr().cast(),
        ..Default::default()
    };
    let result = unsafe { ioctl(file.as_raw_fd(), drm::DRM_IOCTL_VERSION, &raw mut version) };
    let expected = b"nvidia-drm\0";
    (result == 0 && name.iter().zip(expected).all(|(&a, &b)| a as u8 == b)).then_some(file)
}

struct DrmTarget {
    major: i64,
    minor: i64,
    parent: Option<(u64, u64)>,
}

fn options(mut args: impl Iterator<Item = std::ffi::OsString>) -> (Option<PathBuf>, bool) {
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--no-kms")) {
        (args.next().map(PathBuf::from), true)
    } else {
        (first.map(PathBuf::from), false)
    }
}

fn capability_ok(error: i32, no_kms: bool) -> bool {
    const EOPNOTSUPP: i32 = 95;
    const EINVAL: i32 = 22;
    // With modeset=0, stock rejects just these two capabilities with EINVAL.
    matches!(error, 0 | EOPNOTSUPP) || (no_kms && error == EINVAL)
}

fn check_drm(explicit: Option<PathBuf>, no_kms: bool) -> Result<DrmTarget, String> {
    let probe = |path: PathBuf| open_nvidia_node(&path).map(|file| (path, file));
    let (path, file) = match explicit {
        Some(path) => probe(path),
        None => (128..136)
            .map(|index| PathBuf::from(format!("/dev/dri/renderD{index}")))
            .chain((0..8).map(|index| PathBuf::from(format!("/dev/dri/card{index}"))))
            .find_map(probe),
    }
    .ok_or("DRM: no nvidia-drm node found")?;
    let shown = path.to_string_lossy();
    let device = file
        .metadata()
        .map_err(|error| format!("DRM: fstat({shown}) failed: {error}"))?
        .rdev();
    // Linux dev_t encoding used by major() and minor() in <sys/sysmacros.h>.
    let major = ((device >> 8) & 0xfff) | ((device >> 32) & !0xfff);
    let minor = (device & 0xff) | ((device >> 12) & !0xff);
    let fd = file.as_raw_fd();

    let mut info = drm::drm_nvidia_get_dev_info_params::default();
    if unsafe { ioctl(fd, drm::DRM_IOCTL_NVIDIA_GET_DEV_INFO, &raw mut info) } != 0 {
        return Err(format!(
            "DRM: GET_DEV_INFO failed: {}",
            io::Error::last_os_error()
        ));
    }
    let capability_error = |request| {
        if unsafe { ioctl(fd, request, null::<c_void>()) } == 0 {
            0
        } else {
            io::Error::last_os_error().raw_os_error().unwrap_or(-1)
        }
    };
    let fence_error = capability_error(drm::DRM_IOCTL_NVIDIA_FENCE_SUPPORTED);
    let dmabuf_error = capability_error(drm::DRM_IOCTL_NVIDIA_DMABUF_SUPPORTED);
    let mut cap = drm::drm_nvidia_get_client_capability_params {
        capability: 1,
        value: 0,
    };
    let cap_rc = unsafe {
        ioctl(
            fd,
            drm::DRM_IOCTL_NVIDIA_GET_CLIENT_CAPABILITY,
            &raw mut cap,
        )
    };
    let cap_error = if cap_rc == 0 { 0 } else { io::Error::last_os_error().raw_os_error().unwrap_or(-1) };
    let cap_ok = cap_rc == 0 || (minor >= 128 && cap_error == 13);
    drop(file);

    println!(
        "DRM_OK node={shown} dev={major}:{minor} driver=nvidia-drm gpu_id=0x{:x} primary={} alloc={} fence_err={fence_error} dmabuf_err={dmabuf_error} cap1_rc={cap_rc} cap1_err={cap_error} cap1={}",
        info.gpu_id, info.primary_index, info.supports_alloc, cap.value,
    );
    if info.gpu_id == 0
        || !cap_ok
        || !capability_ok(fence_error, no_kms)
        || !capability_ok(dmabuf_error, no_kms)
    {
        return Err("DRM: unexpected UAPI values".into());
    }
    let parent = PathBuf::from(format!("/sys/dev/char/{major}:{minor}/device"))
        .metadata().ok().map(|stat| (stat.dev(), stat.ino()));
    Ok(DrmTarget { major: major as i64, minor: minor as i64, parent })
}

macro_rules! vk_check {
    ($call:expr) => {{
        let result = $call;
        if result != VK_SUCCESS as VkResult {
            return Err(format!("FAIL {} -> {result}", stringify!($call)));
        }
    }};
}

mod vulkan_graphics;

struct QueueFamily {
    index: u32,
    graphics: bool,
}

fn choose_queue(families: &[VkQueueFamilyProperties]) -> Option<QueueFamily> {
    let mut fallback = None;
    for (index, family) in families.iter().enumerate() {
        if family.queueCount == 0 || family.queueFlags & VK_QUEUE_COMPUTE_BIT == 0 {
            continue;
        }
        let graphics = family.queueFlags & VK_QUEUE_GRAPHICS_BIT != 0;
        let queue = QueueFamily {
            index: index as u32,
            graphics,
        };
        if graphics {
            return Some(queue);
        }
        fallback.get_or_insert(queue);
    }
    fallback
}

fn query_queue(
    mut query: impl FnMut(&mut u32, *mut VkQueueFamilyProperties),
) -> Result<QueueFamily, String> {
    let mut count = 0;
    query(&mut count, null_mut());
    if count == 0 {
        return Err("No compute queue family".into());
    }
    let mut families = Vec::new();
    families.try_reserve_exact(count as usize)
        .map_err(|_| "Cannot allocate Vulkan queue family properties")?;
    families.resize(count as usize, VkQueueFamilyProperties::default());
    query(&mut count, families.as_mut_ptr());
    families.truncate(count as usize);
    choose_queue(&families).ok_or_else(|| "No compute queue family".into())
}

fn version_parts(version: u32) -> (u32, u32, u32) {
    (
        (version >> 22) & 0x7f,
        (version >> 12) & 0x3ff,
        version & 0xfff,
    )
}

// Identity order matches the DRM node first, then a unique PCI parent only
// when that Vulkan device did not report a contradictory DRM node.
fn choose_identity<T: Copy>(items: &[(T, bool, bool, bool)]) -> Option<(T, bool)> {
    if let Some((value, _, _, _)) = items.iter().find(|(_, drm, _, _)| *drm) {
        return Some((*value, false));
    }
    let pci_matches = items.iter().filter(|(_, _, pci, _)| *pci).count();
    if pci_matches != 1 { return None; }
    items.iter().find(|(_, _, pci, has_nodes)| *pci && !*has_nodes)
        .map(|(value, _, _, _)| (*value, true))
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn no_kms_is_opt_in_with_or_without_a_node() {
        let node = "/dev/dri/renderD128";
        assert_eq!(options(std::iter::empty()), (None, false));
        assert_eq!(
            options([node.into()].into_iter()),
            (Some(node.into()), false)
        );
        assert_eq!(options(["--no-kms".into()].into_iter()), (None, true));
        assert_eq!(
            options(["--no-kms".into(), node.into()].into_iter()),
            (Some(node.into()), true)
        );
        for no_kms in [false, true] {
            assert!(capability_ok(0, no_kms) && capability_ok(95, no_kms));
            assert_eq!(capability_ok(22, no_kms), no_kms);
            assert!(!capability_ok(13, no_kms));
        }
    }

    #[test]
    fn prefer_graphics_plus_compute_without_losing_compute_only_support() {
        let families = [
            VK_QUEUE_GRAPHICS_BIT,
            VK_QUEUE_COMPUTE_BIT,
            VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT,
        ]
        .map(|flags| VkQueueFamilyProperties {
            queueFlags: flags,
            queueCount: 1,
            ..Default::default()
        });
        assert!(choose_queue(&families[..1]).is_none());
        let compute = choose_queue(&families[..2]).unwrap();
        assert_eq!((compute.index, compute.graphics), (1, false));
        let draw = choose_queue(&families).unwrap();
        assert_eq!((draw.index, draw.graphics), (2, true));
    }

    #[test]
    fn queue_search_covers_the_whole_list_and_skips_empty_families() {
        for (layout, wanted) in [
            ("CBBC", Some((1, true))),
            ("CTTTTTTTTTTTTTTTB", Some((16, true))),
            ("0CB", Some((2, true))),
            ("GCC", Some((1, false))),
            ("TTTTTTTTTTTTTTTTC", Some((16, false))),
            ("0C", Some((1, false))),
            ("", None),
            ("GT", None),
            ("0", None),
        ] {
            let result = query_queue(|count, out| {
                if out.is_null() {
                    *count = layout.len() as u32;
                    return;
                }
                assert_eq!(*count as usize, layout.len());
                for (index, kind) in layout.bytes().enumerate() {
                    let family = VkQueueFamilyProperties {
                        queueCount: u32::from(kind != b'0'),
                        queueFlags: match kind {
                            b'C' => VK_QUEUE_COMPUTE_BIT,
                            b'G' => VK_QUEUE_GRAPHICS_BIT,
                            b'B' | b'0' => VK_QUEUE_COMPUTE_BIT | VK_QUEUE_GRAPHICS_BIT,
                            b'T' => 4,
                            _ => unreachable!(),
                        },
                        ..Default::default()
                    };
                    // SAFETY: out has one initialized slot per byte of layout.
                    unsafe { out.add(index).write(family) };
                }
            });
            assert_eq!(result.ok().map(|q| (q.index, q.graphics)), wanted, "{layout}");
        }
    }

    #[test]
    fn memory_selection_never_uses_entries_after_the_fixed_array() {
        let mut props = VkPhysicalDeviceMemoryProperties {
            memoryTypeCount: u32::MAX, memoryHeapCount: u32::MAX, ..Default::default()
        };
        assert_eq!(find_mem_type(&props, u32::MAX, 1), u32::MAX);
        props.memoryTypes[31].propertyFlags = 1;
        assert_eq!(find_mem_type(&props, u32::MAX, 1), 31);
        props.memoryTypeCount = 31;
        assert_eq!(find_mem_type(&props, u32::MAX, 1), u32::MAX);
    }

    #[test]
    fn exact_drm_wins_over_pci() {
        assert_eq!(
            choose_identity(&[(1, false, true, false), (2, true, false, true)]),
            Some((2, false))
        );
    }

    #[test]
    fn pci_requires_unique_match_without_contradictory_drm() {
        assert_eq!(
            choose_identity(&[(1, false, true, false), (2, false, false, false)]),
            Some((1, true))
        );
        assert_eq!(
            choose_identity(&[(1, false, true, false), (2, false, true, false)]),
            None
        );
        assert_eq!(choose_identity(&[(1, false, true, true)]), None);
    }

    #[test]
    fn vendor_only_never_selects() {
        assert_eq!(choose_identity(&[(1, false, false, false)]), None);
    }
}

struct Instance<'v> {
    vk: &'v Vulkan,
    handle: VkInstance,
}

impl Drop for Instance<'_> {
    fn drop(&mut self) {
        unsafe { (self.vk.destroy_instance)(self.handle, null()) };
    }
}

fn open_instance(vk: &Vulkan) -> Result<Instance<'_>, String> {
    let mut version = 0;
    let mut handle = null_mut();
    unsafe {
        vk_check!((vk.enumerate_instance_version)(&mut version));
        if version < VK_API_VERSION_1_3 {
            let (major, minor, patch) = version_parts(version);
            return Err(format!(
                "Vulkan loader version {major}.{minor}.{patch} < 1.3.0"
            ));
        }
        let app = VkApplicationInfo {
            sType: VK_STRUCTURE_TYPE_APPLICATION_INFO,
            pApplicationName: c"nvdriver_vk_smoke".as_ptr(),
            apiVersion: if version >= VK_API_VERSION_1_4 { VK_API_VERSION_1_4 } else { VK_API_VERSION_1_3 },
            ..Default::default()
        };
        let create = VkInstanceCreateInfo {
            sType: VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
            pApplicationInfo: &app,
            ..Default::default()
        };
        vk_check!((vk.create_instance)(&create, null(), &mut handle));
    }
    Ok(Instance { vk, handle })
}

fn select_device(
    instance: &Instance<'_>,
    drm: DrmTarget,
) -> Result<(VkPhysicalDevice, QueueFamily, String), String> {
    let vk = instance.vk;
    unsafe {
        let mut candidates = None;
        for _ in 0..4 {
            let mut count = 0;
            vk_check!((vk.enumerate_physical_devices)(instance.handle, &mut count, null_mut()));
            if count == 0 { return Err("No Vulkan physical devices found".into()); }
            let mut found = vec![null_mut(); count as usize];
            let result = (vk.enumerate_physical_devices)(instance.handle, &mut count, found.as_mut_ptr());
            if result == VK_SUCCESS as VkResult {
                found.truncate(count as usize);
                candidates = Some(found);
                break;
            }
            if result != VK_INCOMPLETE as VkResult {
                return Err(format!("vkEnumeratePhysicalDevices failed: {result}"));
            }
        }
        let candidates = candidates.ok_or("vkEnumeratePhysicalDevices remained incomplete")?;
        let mut identities = Vec::new();
        for &candidate in &candidates {
            let mut count = 0;
            let mut extensions = None;
            for _ in 0..4 {
                vk_check!((vk.enumerate_device_extension_properties)(candidate, null(), &mut count, null_mut()));
                let mut found = vec![VkExtensionProperties::default(); count as usize];
                let result = (vk.enumerate_device_extension_properties)(candidate, null(), &mut count, found.as_mut_ptr());
                if result == VK_SUCCESS as VkResult { found.truncate(count as usize); extensions = Some(found); break; }
                if result != VK_INCOMPLETE as VkResult { return Err(format!("vkEnumerateDeviceExtensionProperties failed: {result}")); }
            }
            let extensions = extensions.ok_or("vkEnumerateDeviceExtensionProperties remained incomplete")?;
            let has = |name: &[u8], min_rev: u32| extensions.iter().any(|ext| {
                let bytes = &ext.extensionName;
                bytes.get(name.len()) == Some(&0)
                    && bytes.iter().take(name.len()).map(|&byte| byte as u8).eq(name.iter().copied())
                    && ext.specVersion >= min_rev
            });
            let has_drm = has(b"VK_EXT_physical_device_drm", 1);
            let has_pci = has(b"VK_EXT_pci_bus_info", 2);
            if !has_drm && !has_pci { continue; }
            let mut drm_props = VkPhysicalDeviceDrmPropertiesEXT {
                sType: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRM_PROPERTIES_EXT,
                ..Default::default()
            };
            let mut pci_props = VkPhysicalDevicePCIBusInfoPropertiesEXT {
                sType: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT,
                ..Default::default()
            };
            if has_drm && has_pci { drm_props.pNext = (&raw mut pci_props).cast(); }
            let props = if let Some(query) = vk.get_physical_device_properties2 {
                let mut properties = VkPhysicalDeviceProperties2 {
                    sType: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                    pNext: if has_drm { (&raw mut drm_props).cast() } else { (&raw mut pci_props).cast() },
                    ..Default::default()
                };
                query(candidate, &mut properties);
                properties.properties
            } else {
                continue;
            };
            if props.vendorID != 0x10de || props.apiVersion < VK_API_VERSION_1_4 {
                continue;
            }
            let matched = (has_drm && drm_props.hasRender != 0
                && (drm_props.renderMajor, drm_props.renderMinor) == (drm.major, drm.minor))
                || (has_drm && drm_props.hasPrimary != 0
                    && (drm_props.primaryMajor, drm_props.primaryMinor) == (drm.major, drm.minor));
            if matched {
                identities.push(((candidate, props), true, false, true));
                continue;
            }
            let mut same_pci = false;
            if has_pci {
                let path = format!("/sys/bus/pci/devices/{:04x}:{:02x}:{:02x}.{:x}", pci_props.pciDomain, pci_props.pciBus, pci_props.pciDevice, pci_props.pciFunction);
                if let (Some(parent), Ok(stat)) = (drm.parent, Path::new(&path).metadata()) {
                    if parent == (stat.dev(), stat.ino()) {
                        same_pci = true;
                    }
                }
            }
            identities.push(((candidate, props), false, same_pci, has_drm && (drm_props.hasRender != 0 || drm_props.hasPrimary != 0)));
        }
        let ((physical, props), matched_by_pci) = choose_identity(&identities).ok_or_else(|| {
            format!(
                "No unique NVIDIA Vulkan 1.4+ physical device matched DRM node {}:{}",
                drm.major, drm.minor
            )
        })?;
        let name: Vec<_> = props
            .deviceName
            .iter()
            .take_while(|&&byte| byte != 0)
            .map(|&byte| byte as u8)
            .collect();
        let (major, minor, patch) = version_parts(props.apiVersion);
        println!(
            "VK_DEVICE name=\"{}\" vendor=0x{:04x} device=0x{:04x} api={major}.{minor}.{patch} match={}",
            String::from_utf8_lossy(&name),
            props.vendorID,
            props.deviceID,
            if matched_by_pci { "pci" } else { "drm" }
        );
        if props.apiVersion < VK_API_VERSION_1_4 {
            return Err(format!(
                "Expected NVIDIA Vulkan 1.4+ device, got vendor=0x{:04x} api=0x{:x}",
                props.vendorID, props.apiVersion
            ));
        }

        let queue = query_queue(|count, properties| {
            (vk.get_physical_device_queue_family_properties)(physical, count, properties)
        })?;
        println!("VK_QUEUE family={} graphics={}", queue.index, u8::from(queue.graphics));
        Ok((physical, queue, String::from_utf8_lossy(&name).into_owned()))
    }
}

fn find_mem_type(
    properties: &VkPhysicalDeviceMemoryProperties,
    bits: u32,
    required: VkFlags,
) -> u32 {
    properties
        .memoryTypes
        .iter()
        .take(properties.memoryTypeCount as usize)
        .enumerate()
        .find(|(index, kind)| bits & (1 << index) != 0 && kind.propertyFlags & required == required)
        .map_or(u32::MAX, |(index, _)| index as u32)
}
const COMPUTE_SPIRV: &[u32] = &[
    // Header: magic, SPIR-V 1.0, generator=0, bound=26, schema=0
    0x07230203,
    0x00010000,
    0,
    26,
    0,
    // OpCapability Shader
    (2 << 16) | 17,
    1,
    // OpMemoryModel Logical GLSL450
    (3 << 16) | 14,
    0,
    1,
    // OpEntryPoint GLCompute %4 "main" %11
    (6 << 16) | 15,
    5,
    4,
    0x6e69616d,
    0x00000000,
    11,
    // OpExecutionMode %4 LocalSize 64 1 1
    (6 << 16) | 16,
    4,
    17,
    64,
    1,
    1,
    // OpDecorate %11 BuiltIn GlobalInvocationId(28)
    (4 << 16) | 71,
    11,
    11,
    28,
    // OpDecorate %12 ArrayStride 4
    (4 << 16) | 71,
    12,
    6,
    4,
    // OpMemberDecorate %13 0 Offset 0
    (5 << 16) | 72,
    13,
    0,
    35,
    0,
    // OpDecorate %13 BufferBlock(3)
    (3 << 16) | 71,
    13,
    3,
    // OpDecorate %15 DescriptorSet 0
    (4 << 16) | 71,
    15,
    34,
    0,
    // OpDecorate %15 Binding 0
    (4 << 16) | 71,
    15,
    33,
    0,
    // Types & constants
    (2 << 16) | 19,
    2, // %2 = OpTypeVoid
    (3 << 16) | 33,
    3,
    2, // %3 = OpTypeFunction %2
    (4 << 16) | 21,
    6,
    32,
    0, // %6 = OpTypeInt 32 0 (u32)
    (4 << 16) | 43,
    6,
    7,
    0, // %7 = OpConstant %6 0
    (4 << 16) | 43,
    6,
    8,
    3, // %8 = OpConstant %6 3
    (4 << 16) | 43,
    6,
    18,
    7, // %18 = OpConstant %6 7
    (4 << 16) | 23,
    9,
    6,
    3, // %9 = OpTypeVector %6 3
    (4 << 16) | 32,
    10,
    1,
    9, // %10 = OpTypePointer Input %9
    (4 << 16) | 59,
    10,
    11,
    1, // %11 = OpVariable %10 Input
    (3 << 16) | 29,
    12,
    6, // %12 = OpTypeRuntimeArray %6
    (3 << 16) | 30,
    13,
    12, // %13 = OpTypeStruct %12
    (4 << 16) | 32,
    14,
    2,
    13, // %14 = OpTypePointer Uniform %13
    (4 << 16) | 59,
    14,
    15,
    2, // %15 = OpVariable %14 Uniform
    (4 << 16) | 32,
    16,
    1,
    6, // %16 = OpTypePointer Input %6
    (4 << 16) | 32,
    17,
    2,
    6, // %17 = OpTypePointer Uniform %6
    // Function %4 = main()
    (5 << 16) | 54,
    2,
    4,
    0,
    3, // OpFunction %2 %4 None %3
    (2 << 16) | 248,
    5, // %5 = OpLabel
    (5 << 16) | 65,
    16,
    19,
    11,
    7, // %19 = OpAccessChain %16 %11 %7
    (4 << 16) | 61,
    6,
    20,
    19, // %20 = OpLoad %6 %19
    (6 << 16) | 65,
    17,
    21,
    15,
    7,
    20, // %21 = OpAccessChain %17 %15 %7 %20
    (4 << 16) | 61,
    6,
    22,
    21, // %22 = OpLoad %6 %21
    (5 << 16) | 132,
    6,
    23,
    22,
    8, // %23 = OpIMul %6 %22 %8
    (5 << 16) | 128,
    6,
    24,
    23,
    18, // %24 = OpIAdd %6 %23 %18
    (3 << 16) | 62,
    21,
    24,              // OpStore %21 %24
    (1 << 16) | 253, // OpReturn
    (1 << 16) | 56,  // OpFunctionEnd
];

const N: u32 = 256;

unsafe fn check_words(mapped: *const u32, expected: impl Fn(u32) -> u32, label: &str) -> u32 {
    let mut mismatches = 0;
    for index in 0..N {
        let value = unsafe { mapped.add(index as usize).read() };
        let wanted = expected(index);
        if value != wanted {
            if mismatches < 4 {
                if label == "FILL" {
                    eprintln!("FILL mismatch [{index}]=0x{value:08x}");
                } else {
                    eprintln!("COMPUTE mismatch [{index}]={value} want={wanted}");
                }
            }
            mismatches += 1;
        }
    }
    mismatches
}

fn make_device(vk: &Vulkan, pd: VkPhysicalDevice, qf_idx: u32) -> Result<VkDevice, String> {
    let prio = 1.0f32;
    let qci = VkDeviceQueueCreateInfo {
        sType: VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        queueFamilyIndex: qf_idx,
        queueCount: 1,
        pQueuePriorities: &prio,
        ..Default::default()
    };
    let dci = VkDeviceCreateInfo {
        sType: VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
        queueCreateInfoCount: 1,
        pQueueCreateInfos: &qci,
        ..Default::default()
    };
    let mut dev: VkDevice = null_mut();
    unsafe { vk_check!((vk.create_device)(pd, &dci, null(), &mut dev)) };
    Ok(dev)
}

fn workload(
    vk: &Vulkan,
    dev: VkDevice,
    pd: VkPhysicalDevice,
    family: QueueFamily,
    mp: &VkPhysicalDeviceMemoryProperties,
) -> Result<(), String> {
    let qf_idx = family.index;
    // Vulkan writes output handles and reads create-info pointers during these calls.
    // All borrowed storage remains live through the corresponding call and fence.
    unsafe {
        let mut queue: VkQueue = null_mut();
        (vk.get_device_queue)(dev, qf_idx, 0, &mut queue);

        let buf_bytes = u64::from(N) * size_of::<u32>() as u64;

        // The draw reuses both buffers after the compute fence. The host
        // mapping holds a whole image, while the device buffer holds vertices.
        let host_bytes = if family.graphics {
            vulkan_graphics::IMAGE_BYTES as u64
        } else {
            buf_bytes
        };
        let vertex_usage = if family.graphics {
            VK_BUFFER_USAGE_VERTEX_BUFFER_BIT
        } else {
            0
        };
        let bci_dev = VkBufferCreateInfo {
            sType: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            size: buf_bytes,
            usage: VK_BUFFER_USAGE_TRANSFER_SRC_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT
                | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
                | vertex_usage,
            sharingMode: VK_SHARING_MODE_EXCLUSIVE,
            ..Default::default()
        };
        let bci_host = VkBufferCreateInfo {
            sType: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            size: host_bytes,
            usage: VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            sharingMode: VK_SHARING_MODE_EXCLUSIVE,
            ..Default::default()
        };
        let mut dev_buf = 0;
        let mut host_buf = 0;
        vk_check!((vk.create_buffer)(dev, &bci_dev, null(), &mut dev_buf));
        vk_check!((vk.create_buffer)(dev, &bci_host, null(), &mut host_buf));

        let mut req_dev = VkMemoryRequirements::default();
        let mut req_host = VkMemoryRequirements::default();
        (vk.get_buffer_memory_requirements)(dev, dev_buf, &mut req_dev);
        (vk.get_buffer_memory_requirements)(dev, host_buf, &mut req_host);

        let mt_dev = find_mem_type(
            mp,
            req_dev.memoryTypeBits,
            VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
        );
        let mt_host = find_mem_type(
            mp,
            req_host.memoryTypeBits,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        );
        if mt_dev == u32::MAX || mt_host == u32::MAX {
            return Err(format!("Missing memory type (dev={mt_dev} host={mt_host})"));
        }

        let mai_dev = VkMemoryAllocateInfo {
            sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            allocationSize: req_dev.size,
            memoryTypeIndex: mt_dev,
            ..Default::default()
        };
        let mai_host = VkMemoryAllocateInfo {
            sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            allocationSize: req_host.size,
            memoryTypeIndex: mt_host,
            ..Default::default()
        };
        let mut dev_mem = 0;
        let mut host_mem = 0;
        vk_check!((vk.allocate_memory)(dev, &mai_dev, null(), &mut dev_mem));
        vk_check!((vk.allocate_memory)(dev, &mai_host, null(), &mut host_mem));
        vk_check!((vk.bind_buffer_memory)(dev, dev_buf, dev_mem, 0));
        vk_check!((vk.bind_buffer_memory)(dev, host_buf, host_mem, 0));

        let cpci = VkCommandPoolCreateInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            queueFamilyIndex: qf_idx,
            ..Default::default()
        };
        let mut pool: VkCommandPool = 0;
        vk_check!((vk.create_command_pool)(dev, &cpci, null(), &mut pool));

        let cbai = VkCommandBufferAllocateInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            commandPool: pool,
            level: VK_COMMAND_BUFFER_LEVEL_PRIMARY,
            commandBufferCount: if family.graphics { 3 } else { 2 },
            ..Default::default()
        };
        let mut cbs = [null_mut(); 3];
        vk_check!((vk.allocate_command_buffers)(dev, &cbai, cbs.as_mut_ptr()));

        let fci = VkFenceCreateInfo {
            sType: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
            ..Default::default()
        };
        let mut fence: VkFence = 0;
        vk_check!((vk.create_fence)(dev, &fci, null(), &mut fence));

        // ---- Test 1: Hardware VRAM Fill + DMA Copy ----
        let cbbi = VkCommandBufferBeginInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            flags: VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
            ..Default::default()
        };
        vk_check!((vk.begin_command_buffer)(cbs[0], &cbbi));
        (vk.cmd_fill_buffer)(cbs[0], dev_buf, 0, buf_bytes, 0xdeadbeef);
        let bar_fill = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dstAccessMask: VK_ACCESS_TRANSFER_READ_BIT,
            ..Default::default()
        };
        (vk.cmd_pipeline_barrier)(
            cbs[0],
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            0,
            1,
            &bar_fill,
            0,
            null(),
            0,
            null(),
        );
        let copy_region = VkBufferCopy {
            srcOffset: 0,
            dstOffset: 0,
            size: buf_bytes,
            ..Default::default()
        };
        (vk.cmd_copy_buffer)(cbs[0], dev_buf, host_buf, 1, &copy_region);
        let bar_host_read = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dstAccessMask: VK_ACCESS_HOST_READ_BIT,
            ..Default::default()
        };
        (vk.cmd_pipeline_barrier)(
            cbs[0],
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_HOST_BIT,
            0,
            1,
            &bar_host_read,
            0,
            null(),
            0,
            null(),
        );
        vk_check!((vk.end_command_buffer)(cbs[0]));

        let si0 = VkSubmitInfo {
            sType: VK_STRUCTURE_TYPE_SUBMIT_INFO,
            commandBufferCount: 1,
            pCommandBuffers: &cbs[0],
            ..Default::default()
        };
        vk_check!((vk.queue_submit)(queue, 1, &si0, fence));
        vk_check!((vk.wait_for_fences)(dev, 1, &fence, 1, 5_000_000_000));
        vk_check!((vk.reset_fences)(dev, 1, &fence));

        let mut mapped: *mut c_void = null_mut();
        vk_check!((vk.map_memory)(dev, host_mem, 0, host_bytes, 0, &mut mapped));
        let mapped = mapped.cast::<u32>();
        let fill_bad = check_words(mapped, |_| 0xdeadbeef, "FILL");
        if fill_bad != 0 {
            return Err(format!("VK_TRANSFER_FAIL mismatches={fill_bad}"));
        }
        println!("VK_TRANSFER_OK dwords={N} pattern=0xdeadbeef");

        for index in 0..N {
            mapped.add(index as usize).write(100 + index);
        }

        let smci = VkShaderModuleCreateInfo {
            sType: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            codeSize: size_of_val(COMPUTE_SPIRV),
            pCode: COMPUTE_SPIRV.as_ptr(),
            ..Default::default()
        };
        let mut shader: VkShaderModule = 0;
        vk_check!((vk.create_shader_module)(dev, &smci, null(), &mut shader));

        let dslb = VkDescriptorSetLayoutBinding {
            binding: 0,
            descriptorType: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
            descriptorCount: 1,
            stageFlags: VK_SHADER_STAGE_COMPUTE_BIT,
            ..Default::default()
        };
        let dslci = VkDescriptorSetLayoutCreateInfo {
            sType: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
            bindingCount: 1,
            pBindings: &dslb,
            ..Default::default()
        };
        let mut dsl: VkDescriptorSetLayout = 0;
        vk_check!((vk.create_descriptor_set_layout)(
            dev,
            &dslci,
            null(),
            &mut dsl
        ));

        let plci = VkPipelineLayoutCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
            setLayoutCount: 1,
            pSetLayouts: &dsl,
            ..Default::default()
        };
        let mut pl: VkPipelineLayout = 0;
        vk_check!((vk.create_pipeline_layout)(dev, &plci, null(), &mut pl));

        let cp_info = VkComputePipelineCreateInfo {
            sType: VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
            stage: VkPipelineShaderStageCreateInfo {
                sType: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                stage: VK_SHADER_STAGE_COMPUTE_BIT,
                module: shader,
                pName: c"main".as_ptr(),
                ..Default::default()
            },
            layout: pl,
            ..Default::default()
        };
        let mut pipe: VkPipeline = 0;
        vk_check!((vk.create_compute_pipelines)(
            dev,
            0,
            1,
            &cp_info,
            null(),
            &mut pipe
        ));

        let dps = VkDescriptorPoolSize {
            type_: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
            descriptorCount: 1,
            ..Default::default()
        };
        let dpci = VkDescriptorPoolCreateInfo {
            sType: VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
            maxSets: 1,
            poolSizeCount: 1,
            pPoolSizes: &dps,
            ..Default::default()
        };
        let mut dpool: VkDescriptorPool = 0;
        vk_check!((vk.create_descriptor_pool)(dev, &dpci, null(), &mut dpool));

        let dsai = VkDescriptorSetAllocateInfo {
            sType: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
            descriptorPool: dpool,
            descriptorSetCount: 1,
            pSetLayouts: &dsl,
            ..Default::default()
        };
        let mut dset: VkDescriptorSet = 0;
        vk_check!((vk.allocate_descriptor_sets)(dev, &dsai, &mut dset));

        let dbi = VkDescriptorBufferInfo {
            buffer: dev_buf,
            offset: 0,
            range: buf_bytes,
            ..Default::default()
        };
        let wds = VkWriteDescriptorSet {
            sType: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
            dstSet: dset,
            dstBinding: 0,
            descriptorCount: 1,
            descriptorType: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
            pBufferInfo: &dbi,
            ..Default::default()
        };
        (vk.update_descriptor_sets)(dev, 1, &wds, 0, null());

        vk_check!((vk.begin_command_buffer)(cbs[1], &cbbi));
        (vk.cmd_copy_buffer)(cbs[1], host_buf, dev_buf, 1, &copy_region);
        let bar_h2c = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dstAccessMask: VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
            ..Default::default()
        };
        (vk.cmd_pipeline_barrier)(
            cbs[1],
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
            0,
            1,
            &bar_h2c,
            0,
            null(),
            0,
            null(),
        );
        (vk.cmd_bind_pipeline)(cbs[1], VK_PIPELINE_BIND_POINT_COMPUTE, pipe);
        (vk.cmd_bind_descriptor_sets)(
            cbs[1],
            VK_PIPELINE_BIND_POINT_COMPUTE,
            pl,
            0,
            1,
            &dset,
            0,
            null(),
        );
        (vk.cmd_dispatch)(cbs[1], N / 64, 1, 1);
        let bar_c2h = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            srcAccessMask: VK_ACCESS_SHADER_WRITE_BIT,
            dstAccessMask: VK_ACCESS_TRANSFER_READ_BIT,
            ..Default::default()
        };
        (vk.cmd_pipeline_barrier)(
            cbs[1],
            VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            0,
            1,
            &bar_c2h,
            0,
            null(),
            0,
            null(),
        );
        (vk.cmd_copy_buffer)(cbs[1], dev_buf, host_buf, 1, &copy_region);
        (vk.cmd_pipeline_barrier)(
            cbs[1],
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_HOST_BIT,
            0,
            1,
            &bar_host_read,
            0,
            null(),
            0,
            null(),
        );
        vk_check!((vk.end_command_buffer)(cbs[1]));

        let si1 = VkSubmitInfo {
            sType: VK_STRUCTURE_TYPE_SUBMIT_INFO,
            commandBufferCount: 1,
            pCommandBuffers: &cbs[1],
            ..Default::default()
        };
        vk_check!((vk.queue_submit)(queue, 1, &si1, fence));
        vk_check!((vk.wait_for_fences)(dev, 1, &fence, 1, 5_000_000_000));
        vk_check!((vk.queue_wait_idle)(queue));

        let comp_bad = check_words(mapped, |index| (100 + index) * 3 + 7, "COMPUTE");
        if comp_bad != 0 {
            return Err(format!("VK_COMPUTE_FAIL mismatches={comp_bad}"));
        }
        let first = mapped.read();
        let last = mapped.add((N - 1) as usize).read();
        println!("VK_COMPUTE_OK dwords={N} sample0={first} sample255={last}");

        if family.graphics {
            vulkan_graphics::run(
                vk,
                mp,
                vulkan_graphics::Submission {
                    device: dev,
                    physical: pd,
                    queue,
                    command: cbs[2],
                    fence,
                    host: host_buf,
                    vertex: dev_buf,
                    mapped: mapped.cast(),
                },
            )?;
        } else {
            println!("VK_GRAPHICS_SKIP reason=no_graphics_queue");
        }

        (vk.unmap_memory)(dev, host_mem);
        (vk.destroy_descriptor_pool)(dev, dpool, null());
        (vk.destroy_pipeline)(dev, pipe, null());
        (vk.destroy_pipeline_layout)(dev, pl, null());
        (vk.destroy_descriptor_set_layout)(dev, dsl, null());
        (vk.destroy_shader_module)(dev, shader, null());
        (vk.destroy_fence)(dev, fence, null());
        (vk.destroy_command_pool)(dev, pool, null());
        (vk.destroy_buffer)(dev, host_buf, null());
        (vk.destroy_buffer)(dev, dev_buf, null());
        (vk.free_memory)(dev, host_mem, null());
        (vk.free_memory)(dev, dev_mem, null());
    }
    Ok(())
}

/// The desktop probe always expects KMS capabilities.
#[allow(dead_code)]
pub(crate) fn run_with_node(
    path: Option<PathBuf>,
    expected: Option<&str>,
) -> Result<String, String> {
    run(path, expected, false)
}

fn run(path: Option<PathBuf>, expected: Option<&str>, no_kms: bool) -> Result<String, String> {
    let drm = check_drm(path, no_kms)?;
    let vk = Vulkan::load()?;
    let instance = open_instance(&vk)?;
    let (physical, queue_family, name) = select_device(&instance, drm)?;
    if expected.is_some_and(|pattern| !name.contains(pattern)) {
        return Err(format!("Unexpected Vulkan renderer: {name}"));
    }
    let mut mp = VkPhysicalDeviceMemoryProperties::default();
    // SAFETY: select_device returned a live physical device from this instance.
    unsafe { (vk.get_physical_device_memory_properties)(physical, &mut mp) };
    if mp.memoryTypeCount as usize > mp.memoryTypes.len() {
        return Err("Invalid Vulkan memory type count".into());
    }
    let device = make_device(&vk, physical, queue_family.index)?;
    if let Err(error) = workload(&vk, device, physical, queue_family, &mp) {
        // The process exits immediately. As in the original test, let the OS
        // reclaim resources after a failed call or unsignaled fence.
        std::mem::forget(instance);
        std::mem::forget(vk);
        return Err(error);
    }
    unsafe { (vk.destroy_device)(device, null()) };
    drop(instance);
    println!("VK_SMOKE_PASS");
    Ok(name)
}

#[allow(dead_code)] // Also imported by the desktop probe.
fn main() -> ExitCode {
    let (path, no_kms) = options(env::args_os().skip(1));
    match run(path, None, no_kms) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
