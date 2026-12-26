// SPDX-License-Identifier: MIT
//! DRM/KMS and NVKMS smoke test for nvidia_rs_drm and nvidia_rs_modeset.
//! Build: rustc --edition=2024 -O tools/desktop_drm_smoke.rs -o target/desktop-drm-smoke
//! Use -C target-feature=+crt-static for an initramfs executable.

mod desktop_drm_abi;

use desktop_drm_abi::*;
use std::{
    env,
    ffi::{c_int, c_long, c_ulong, c_void, OsStr},
    fmt::Write,
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::ffi::OsStrExt,
    },
    path::Path,
    process::ExitCode,
    ptr,
};

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn mprotect(address: *mut c_void, length: usize, protection: c_int) -> c_int;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
    fn poll(fds: *mut pollfd, count: c_ulong, timeout: c_int) -> c_int;
    fn sysconf(name: c_int) -> c_long;
}

#[derive(Default)]
struct Report {
    open_drm: bool,
    version: bool,
    client_caps: bool,
    resources: bool,
    connector: bool,
    dumb_fb: bool,
    dev_info: bool,
    dmabuf_fence_supported: bool,
    gem_nvkms: bool,
    prime_dmabuf: bool,
    gem_usermem: bool,
    semsurf_sync: bool,
    dpy_conn_roundtrip: bool,
    crtc_crc32: bool,
    unique_id: bool,
    modeset_ioctl: bool,
    nvkms_permissions: bool,
    nvkms_events: bool,
    nvkms_connector_queries: bool,
    nvkms_modes: bool,
    nvkms_display_controls: bool,
    nvkms_attributes: bool,
    nvkms_groups: bool,
    drm_permissions: bool,
    driver_name: Vec<u8>,
    modeset_path: Vec<u8>,
    gpu_id: u32,
    count_crtcs: u32,
    count_connectors: u32,
    count_encoders: u32,
    count_modes: u32,
    first_crtc_id: u32,
    first_connector_id: u32,
    dpy_id: u32,
    unique_id_1: u64,
    unique_id_2: u64,
}

impl Report {
    fn checks(&self) -> [(&'static str, bool); 24] {
        [
            ("open_drm", self.open_drm),
            ("version", self.version),
            ("client_caps", self.client_caps),
            ("resources", self.resources),
            ("connector", self.connector),
            ("dumb_fb", self.dumb_fb),
            ("dev_info", self.dev_info),
            ("dmabuf_fence_supported", self.dmabuf_fence_supported),
            ("gem_nvkms", self.gem_nvkms),
            ("prime_dmabuf", self.prime_dmabuf),
            ("gem_usermem", self.gem_usermem),
            ("semsurf_sync", self.semsurf_sync),
            ("dpy_conn_roundtrip", self.dpy_conn_roundtrip),
            ("crtc_crc32", self.crtc_crc32),
            ("unique_id", self.unique_id),
            ("modeset_ioctl", self.modeset_ioctl),
            ("nvkms_permissions", self.nvkms_permissions),
            ("nvkms_events", self.nvkms_events),
            ("nvkms_connector_queries", self.nvkms_connector_queries),
            ("nvkms_modes", self.nvkms_modes),
            ("nvkms_display_controls", self.nvkms_display_controls),
            ("nvkms_attributes", self.nvkms_attributes),
            ("nvkms_groups", self.nvkms_groups),
            ("drm_permissions", self.drm_permissions),
        ]
    }

    fn print(&self, path: &Path) -> bool {
        let checks = self.checks();
        let passed = checks.iter().all(|(_, ok)| *ok);
        print!(
            concat!(
                "{{\"passed\": {}, \"drm_path\": {}, \"driver_name\": {}, \"modeset_path\": {}, ",
                "\"gpu_id\": {}, \"counts\": {{\"crtcs\": {}, \"connectors\": {}, \"encoders\": {}, \"modes\": {}}}, ",
                "\"dpy_id\": {}, \"unique_ids\": [{}, {}], \"checks\": {{"
            ),
            passed, json_string(path.as_os_str().as_bytes()), json_string(&self.driver_name),
            json_string(&self.modeset_path), self.gpu_id, self.count_crtcs, self.count_connectors,
            self.count_encoders, self.count_modes, self.dpy_id, self.unique_id_1, self.unique_id_2,
        );
        for (index, (name, ok)) in checks.into_iter().enumerate() {
            if index != 0 {
                print!(", ");
            }
            print!("\"{name}\": {ok}");
        }
        println!("}}}}");
        passed
    }
}

fn json_string(bytes: &[u8]) -> String {
    let mut out = String::from("\"");
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(byte.into());
            }
            0x20..=0x7e => out.push(byte.into()),
            _ => write!(&mut out, "\\u{byte:04x}").expect("string write"),
        }
    }
    out.push('"');
    out
}

fn open_device(path: &Path) -> Option<File> {
    OpenOptions::new().read(true).write(true).open(path).ok()
}

fn send<T>(fd: RawFd, request: c_ulong, value: &mut T) -> i32 {
    debug_assert_eq!(((request >> 16) & 0x3fff) as usize, size_of::<T>());
    unsafe { ioctl(fd, request, ptr::from_mut(value)) }
}

fn call<T>(fd: RawFd, request: c_ulong, value: &mut T) -> Option<()> {
    require(send(fd, request, value) == 0)
}

fn require(condition: bool) -> Option<()> {
    condition.then_some(())
}

fn address<T>(value: *mut T) -> u64 {
    value.expose_provenance() as u64
}

fn descriptor(fd: RawFd) -> Option<OwnedFd> {
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
}

fn c_bytes<const N: usize>(data: &[core::ffi::c_char; N]) -> &[u8] {
    let length = data.iter().position(|&b| b == 0).unwrap_or(N);
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), length) }
}

fn check_version(fd: RawFd, report: &mut Report) -> Option<()> {
    let mut name = [0; 64];
    let mut date = [0; 64];
    let mut desc = [0; 128];
    let mut version = drm_version {
        name: name.as_mut_ptr(),
        name_len: (name.len() - 1) as _,
        date: date.as_mut_ptr(),
        date_len: (date.len() - 1) as _,
        desc: desc.as_mut_ptr(),
        desc_len: (desc.len() - 1) as _,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_VERSION, &mut version)?;
    name[(version.name_len as usize).min(name.len() - 1)] = 0;
    report.driver_name = c_bytes(&name).to_vec();
    require(matches!(
        report.driver_name.as_slice(),
        b"nvidia-drm" | b"nvidia-rs-drm"
    ))
}

fn check_client_caps(fd: RawFd) -> Option<()> {
    for capability in [DRM_CLIENT_CAP_UNIVERSAL_PLANES, DRM_CLIENT_CAP_ATOMIC].map(u64::from) {
        call(
            fd,
            DRM_IOCTL_SET_CLIENT_CAP,
            &mut drm_set_client_cap {
                capability,
                value: 1,
            },
        )?;
        let mut caps = drm_nvidia_get_client_capability_params {
            capability,
            value: 0,
        };
        call(fd, DRM_IOCTL_NVIDIA_GET_CLIENT_CAPABILITY, &mut caps)?;
        require(caps.value == 1)?;
    }
    Some(())
}

fn connector_edid(fd: RawFd, props: &[u32], values: &[u64]) -> Option<()> {
    const EDID_HEADER: [u8; 8] = [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
    let mut bytes = [0u8; 2048];

    for (&prop_id, &value) in props.iter().zip(values) {
        let mut prop = drm_mode_get_property {
            prop_id,
            ..Default::default()
        };
        if call(fd, DRM_IOCTL_MODE_GETPROPERTY, &mut prop).is_none()
            || c_bytes(&prop.name) != b"EDID"
        {
            continue;
        }
        let mut blob = drm_mode_get_blob {
            blob_id: value as u32,
            ..Default::default()
        };
        require(blob.blob_id != 0)?;
        call(fd, DRM_IOCTL_MODE_GETPROPBLOB, &mut blob)?;
        let len = blob.length as usize;
        require((128..=bytes.len()).contains(&len) && len % 128 == 0)?;
        blob.data = address(bytes.as_mut_ptr());
        call(fd, DRM_IOCTL_MODE_GETPROPBLOB, &mut blob)?;
        require(blob.length as usize == len && bytes.starts_with(&EDID_HEADER))?;
        return require(
            bytes[..len]
                .chunks_exact(128)
                .all(|block| block.iter().copied().fold(0u8, u8::wrapping_add) == 0),
        );
    }
    None
}

fn resources_and_connector(fd: RawFd, report: &mut Report) -> Option<()> {
    let mut res = drm_mode_card_res::default();
    call(fd, DRM_IOCTL_MODE_GETRESOURCES, &mut res)?;
    report.count_crtcs = res.count_crtcs;
    report.count_connectors = res.count_connectors;
    report.count_encoders = res.count_encoders;
    require(res.count_crtcs >= 1 && res.count_connectors >= 1 && res.count_encoders >= 1)?;

    let (mut fbs, mut crtcs, mut connectors, mut encoders) =
        ([0u32; 32], [0u32; 32], [0u32; 32], [0u32; 32]);
    res.fb_id_ptr = address(fbs.as_mut_ptr());
    res.crtc_id_ptr = address(crtcs.as_mut_ptr());
    res.connector_id_ptr = address(connectors.as_mut_ptr());
    res.encoder_id_ptr = address(encoders.as_mut_ptr());
    res.count_fbs = res.count_fbs.min(fbs.len() as u32);
    res.count_crtcs = res.count_crtcs.min(crtcs.len() as u32);
    res.count_connectors = res.count_connectors.min(connectors.len() as u32);
    res.count_encoders = res.count_encoders.min(encoders.len() as u32);
    call(fd, DRM_IOCTL_MODE_GETRESOURCES, &mut res)?;
    require(crtcs[0] != 0 && connectors[0] != 0)?;
    report.first_crtc_id = crtcs[0];
    report.first_connector_id = connectors[0];
    report.resources = true;

    let mut conn = drm_mode_get_connector {
        connector_id: report.first_connector_id,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_MODE_GETCONNECTOR, &mut conn)?;
    report.count_modes = conn.count_modes;
    require(conn.count_modes >= 1)?;
    let mut modes = [drm_mode_modeinfo::default(); 64];
    let mut props = [0u32; 32];
    let mut values = [0u64; 32];
    let mut encoders = [0u32; 16];
    conn.modes_ptr = address(modes.as_mut_ptr());
    conn.props_ptr = address(props.as_mut_ptr());
    conn.prop_values_ptr = address(values.as_mut_ptr());
    conn.encoders_ptr = address(encoders.as_mut_ptr());
    conn.count_modes = conn.count_modes.min(modes.len() as u32);
    conn.count_props = conn.count_props.min(props.len() as u32);
    conn.count_encoders = conn.count_encoders.min(encoders.len() as u32);
    call(fd, DRM_IOCTL_MODE_GETCONNECTOR, &mut conn)?;
    require(conn.count_modes >= 1 && modes[0].hdisplay != 0 && modes[0].vdisplay != 0)?;
    let count = conn.count_props as usize;
    connector_edid(fd, props.get(..count)?, values.get(..count)?)?;
    report.connector = true;
    Some(())
}

struct Mapping {
    start: *mut u8,
    bytes: usize,
}

impl Mapping {
    fn new(bytes: usize, flags: u32, fd: RawFd, offset: u64) -> Option<Self> {
        let start = unsafe {
            mmap(
                ptr::null_mut(),
                bytes,
                (PROT_READ | PROT_WRITE) as c_int,
                flags as c_int,
                fd,
                offset as i64,
            )
        };
        (start.addr() != usize::MAX).then(|| Self {
            start: start.cast(),
            bytes,
        })
    }

    fn round_trip(&self, expected: [u32; 2]) -> Option<()> {
        require(self.bytes >= size_of_val(&expected))?;
        let words = self.start.cast::<u32>();
        unsafe {
            words.write_volatile(expected[0]);
            words.add(1).write_volatile(expected[1]);
            require([words.read_volatile(), words.add(1).read_volatile()] == expected)
        }
    }

    fn fill(&self, byte: u8) {
        unsafe { self.start.write_bytes(byte, self.bytes) };
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { munmap(self.start.cast(), self.bytes) };
    }
}

struct Dumb {
    fd: RawFd,
    info: drm_mode_create_dumb,
}

impl Dumb {
    fn create(fd: RawFd, width: u32, height: u32) -> Option<Self> {
        let mut info = drm_mode_create_dumb {
            width,
            height,
            bpp: 32,
            ..Default::default()
        };
        call(fd, DRM_IOCTL_MODE_CREATE_DUMB, &mut info)?;
        Some(Self { fd, info })
    }

    fn destroy(&mut self) -> Option<()> {
        let handle = std::mem::take(&mut self.info.handle);
        call(
            self.fd,
            DRM_IOCTL_MODE_DESTROY_DUMB,
            &mut drm_mode_destroy_dumb { handle },
        )
    }

    fn map(&self) -> Option<Mapping> {
        let mut req = drm_mode_map_dumb {
            handle: self.info.handle,
            ..Default::default()
        };
        call(self.fd, DRM_IOCTL_MODE_MAP_DUMB, &mut req)?;
        Mapping::new(
            usize::try_from(self.info.size).ok()?,
            MAP_SHARED,
            self.fd,
            req.offset,
        )
    }

    fn framebuffer(&self) -> Option<Framebuffer> {
        let mut fb = drm_mode_fb_cmd2 {
            width: self.info.width,
            height: self.info.height,
            pixel_format: NV_DRM_FORMAT_XRGB8888,
            handles: [self.info.handle, 0, 0, 0],
            pitches: [self.info.pitch, 0, 0, 0],
            ..Default::default()
        };
        call(self.fd, DRM_IOCTL_MODE_ADDFB2, &mut fb)?;
        Some(Framebuffer {
            fd: self.fd,
            id: fb.fb_id,
        })
    }
}

impl Drop for Dumb {
    fn drop(&mut self) {
        if self.info.handle != 0 {
            let _ = self.destroy();
        }
    }
}

struct Framebuffer {
    fd: RawFd,
    id: u32,
}

impl Framebuffer {
    fn remove(&mut self) -> Option<()> {
        let mut id = std::mem::take(&mut self.id);
        call(self.fd, DRM_IOCTL_MODE_RMFB, &mut id)
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        if self.id != 0 {
            let _ = self.remove();
        }
    }
}

fn check_vblank(fd: RawFd, report: &Report) -> Option<()> {
    let mut modes = [drm_mode_modeinfo::default(); 64];
    let mut connector = drm_mode_get_connector {
        connector_id: report.first_connector_id,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_MODE_GETCONNECTOR, &mut connector)?;
    require((1..=modes.len() as u32).contains(&connector.count_modes))?;
    connector.modes_ptr = address(modes.as_mut_ptr());
    connector.count_props = 0;
    connector.count_encoders = 0;
    call(fd, DRM_IOCTL_MODE_GETCONNECTOR, &mut connector)?;
    require((1..=modes.len() as u32).contains(&connector.count_modes))?;

    let mode = modes[0];
    let dumb = Dumb::create(fd, u32::from(mode.hdisplay), u32::from(mode.vdisplay))?;
    let fb = dumb.framebuffer()?;
    let mut connector_id = report.first_connector_id;
    let mut crtc = drm_mode_crtc {
        crtc_id: report.first_crtc_id,
        mode_valid: 1,
        count_connectors: 1,
        set_connectors_ptr: address(&raw mut connector_id),
        fb_id: fb.id,
        mode,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_MODE_SETCRTC, &mut crtc)?;

    // The reply variant initializes the entire union, including the request's signal slot.
    let mut first = drm_wait_vblank {
        reply: drm_wait_vblank_reply {
            type_: DRM_VBLANK_RELATIVE,
            ..Default::default()
        },
    };
    let mut next = drm_wait_vblank {
        reply: drm_wait_vblank_reply {
            type_: DRM_VBLANK_RELATIVE,
            sequence: 2,
            ..Default::default()
        },
    };
    let ok = call(fd, DRM_IOCTL_WAIT_VBLANK, &mut first).is_some()
        && call(fd, DRM_IOCTL_WAIT_VBLANK, &mut next).is_some()
        && unsafe { next.reply.sequence.wrapping_sub(first.reply.sequence) >= 2 };

    crtc.fb_id = 0;
    crtc.mode_valid = 0;
    crtc.count_connectors = 0;
    crtc.set_connectors_ptr = 0;
    call(fd, DRM_IOCTL_MODE_SETCRTC, &mut crtc)?;
    require(ok)
}

fn check_dumb_fb(fd: RawFd) -> Option<()> {
    let mut dumb = Dumb::create(fd, 256, 256)?;
    require(dumb.info.handle != 0 && dumb.info.pitch >= 256 * 4 && dumb.info.size != 0)?;
    dumb.map()?.round_trip([0xdeadbeef, 0x12345678])?;
    let mut fb = dumb.framebuffer()?;
    require(fb.id != 0)?;
    fb.remove()?;
    dumb.destroy()
}

fn check_dev_info(fd: RawFd, report: &mut Report) -> Option<()> {
    let mut info = drm_nvidia_get_dev_info_params::default();
    call(fd, DRM_IOCTL_NVIDIA_GET_DEV_INFO, &mut info)?;
    report.gpu_id = info.gpu_id;
    require(info.supports_alloc == 1 && info.supports_sync_fd == 1 && info.supports_semsurf == 1)
}

fn check_dmabuf_and_fence_supported(fd: RawFd) -> bool {
    unsafe {
        ioctl(
            fd,
            DRM_IOCTL_NVIDIA_DMABUF_SUPPORTED,
            ptr::null_mut::<c_void>(),
        ) == 0
            && ioctl(
                fd,
                DRM_IOCTL_NVIDIA_FENCE_SUPPORTED,
                ptr::null_mut::<c_void>(),
            ) == 0
    }
}

fn check_fence(fd: &OwnedFd, timeout: i32, status: i32) -> Option<()> {
    let mut poll_fd = pollfd {
        fd: fd.as_raw_fd(),
        events: POLLIN as i16,
        revents: 0,
    };
    require(unsafe { poll(&mut poll_fd, 1, timeout) } == i32::from(status != 0))?;
    let mut info = sync_file_info::default();
    call(fd.as_raw_fd(), SYNC_IOC_FILE_INFO, &mut info)?;
    require(info.status == status)
}

struct Gem {
    fd: RawFd,
    handle: u32,
}

impl Gem {
    fn nvkms(fd: RawFd, size: u64) -> Option<Self> {
        let mut alloc = drm_nvidia_gem_alloc_nvkms_memory_params {
            memory_size: size,
            ..Default::default()
        };
        call(fd, DRM_IOCTL_NVIDIA_GEM_ALLOC_NVKMS_MEMORY, &mut alloc)?;
        require(alloc.handle != 0)?;
        Some(Self {
            fd,
            handle: alloc.handle,
        })
    }

    fn prime(&self) -> Option<OwnedFd> {
        let mut req = drm_prime_handle {
            handle: self.handle,
            flags: DRM_CLOEXEC | DRM_RDWR,
            fd: -1,
        };
        call(self.fd, DRM_IOCTL_PRIME_HANDLE_TO_FD, &mut req)?;
        descriptor(req.fd)
    }

    fn identify(&self, expected: u32) -> Option<()> {
        let mut req = drm_nvidia_gem_identify_object_params {
            handle: self.handle,
            ..Default::default()
        };
        call(self.fd, DRM_IOCTL_NVIDIA_GEM_IDENTIFY_OBJECT, &mut req)?;
        require(req.object_type == expected)
    }
}

impl Drop for Gem {
    fn drop(&mut self) {
        if self.handle != 0 {
            let _ = call(
                self.fd,
                DRM_IOCTL_GEM_CLOSE,
                &mut drm_gem_close {
                    handle: self.handle,
                    pad: 0,
                },
            );
        }
    }
}

fn allocate_fence(fd: RawFd, handle: u32, ms: u32, value: u64) -> Option<OwnedFd> {
    let mut req = drm_nvidia_semsurf_fence_create_params {
        fence_context_handle: handle,
        timeout_value_ms: ms,
        wait_value: value,
        fd: -1,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_NVIDIA_SEMSURF_FENCE_CREATE, &mut req)?;
    descriptor(req.fd)
}

fn check_gem_nvkms_prime_and_semsurf(fd: RawFd, report: &mut Report) -> Option<()> {
    const SIZE: usize = 65536;
    let nvkms = Gem::nvkms(fd, SIZE as u64)?;
    let mut map = drm_nvidia_gem_map_offset_params {
        handle: nvkms.handle,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_NVIDIA_GEM_MAP_OFFSET, &mut map)?;
    Mapping::new(SIZE, MAP_SHARED, fd, map.offset)?.round_trip([0xcafebabe, 0xdeadbeef])?;
    nvkms.identify(0)?;

    let mut export_id = 0u64;
    let mut export = drm_nvidia_gem_export_nvkms_memory_params {
        handle: nvkms.handle,
        nvkms_params_ptr: address(&raw mut export_id),
        nvkms_params_size: size_of_val(&export_id) as u64,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_NVIDIA_GEM_EXPORT_NVKMS_MEMORY, &mut export)?;
    require(export_id != 0)?;
    let mut import = drm_nvidia_gem_import_nvkms_memory_params {
        mem_size: SIZE as u64,
        nvkms_params_ptr: address(&raw mut export_id),
        nvkms_params_size: size_of_val(&export_id) as u64,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_NVIDIA_GEM_IMPORT_NVKMS_MEMORY, &mut import)?;
    require(import.handle != 0)?;
    let _imported = Gem {
        fd,
        handle: import.handle,
    };
    report.gem_nvkms = true;

    let dmabuf = nvkms.prime()?;
    let mut prime_import = drm_prime_handle {
        fd: dmabuf.as_raw_fd(),
        ..Default::default()
    };
    call(fd, DRM_IOCTL_PRIME_FD_TO_HANDLE, &mut prime_import)?;
    require(prime_import.handle != 0)?;
    let _prime = (prime_import.handle != nvkms.handle).then(|| Gem {
        fd,
        handle: prime_import.handle,
    });
    drop(dmabuf);
    report.prime_dmabuf = true;

    let mut context = drm_nvidia_semsurf_fence_ctx_create_params::default();
    call(fd, DRM_IOCTL_NVIDIA_SEMSURF_FENCE_CTX_CREATE, &mut context)?;
    require(context.handle != 0)?;
    let _fence_context = Gem {
        fd,
        handle: context.handle,
    };
    let signaled = allocate_fence(fd, context.handle, 100, 0)?;
    let mut attach = drm_nvidia_semsurf_fence_attach_params {
        handle: nvkms.handle,
        fence_context_handle: context.handle,
        timeout_value_ms: 100,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_NVIDIA_SEMSURF_FENCE_ATTACH, &mut attach)?;

    let pending = allocate_fence(fd, context.handle, 2000, 1)?;
    check_fence(&pending, 0, 0)?;
    let mut wait = drm_nvidia_semsurf_fence_wait_params {
        fence_context_handle: context.handle,
        fd: signaled.as_raw_fd(),
        pre_wait_value: 0,
        post_wait_value: 1,
    };
    call(fd, DRM_IOCTL_NVIDIA_SEMSURF_FENCE_WAIT, &mut wait)?;
    check_fence(&pending, 1000, 1)?;
    drop(pending);

    // No producer writes value 2, so the pending fence must time out.
    let timeout = allocate_fence(fd, context.handle, 40, 2)?;
    check_fence(&timeout, 1000, -(ETIMEDOUT as i32))?;
    drop(signaled);
    report.semsurf_sync = true;
    Some(())
}

fn check_gem_usermem(fd: RawFd) -> Option<()> {
    let page = unsafe { sysconf(_SC_PAGESIZE) };
    let size = if page > 0 { page as usize * 4 } else { 16384 };
    let buffer = Mapping::new(size, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)?;
    buffer.fill(0x5a);

    let mut import = drm_nvidia_gem_import_userspace_memory_params {
        size: size as u64,
        address: address(buffer.start),
        handle: 0,
    };
    call(
        fd,
        DRM_IOCTL_NVIDIA_GEM_IMPORT_USERSPACE_MEMORY,
        &mut import,
    )?;
    require(import.handle != 0)?;
    let gem = Gem {
        fd,
        handle: import.handle,
    };
    gem.identify(2)
}

fn check_dpy_conn_roundtrip(fd: RawFd, report: &mut Report) -> Option<()> {
    require(report.first_connector_id != 0)?;
    let mut to_dpy = drm_nvidia_get_dpy_id_for_connector_id_params {
        connector_id: report.first_connector_id,
        dpy_id: 0,
    };
    call(
        fd,
        DRM_IOCTL_NVIDIA_GET_DPY_ID_FOR_CONNECTOR_ID,
        &mut to_dpy,
    )?;
    require(to_dpy.dpy_id != 0)?;
    report.dpy_id = to_dpy.dpy_id;
    let mut to_conn = drm_nvidia_get_connector_id_for_dpy_id_params {
        dpy_id: to_dpy.dpy_id,
        connector_id: 0,
    };
    call(
        fd,
        DRM_IOCTL_NVIDIA_GET_CONNECTOR_ID_FOR_DPY_ID,
        &mut to_conn,
    )?;
    require(to_conn.connector_id == report.first_connector_id)
}

fn check_crtc_crc32(fd: RawFd, crtc_id: u32) -> Option<()> {
    require(crtc_id != 0)?;
    let mut v1 = drm_nvidia_get_crtc_crc32_params {
        crtc_id,
        ..Default::default()
    };
    let mut v2 = drm_nvidia_get_crtc_crc32_v2_params {
        crtc_id,
        ..Default::default()
    };
    call(fd, DRM_IOCTL_NVIDIA_GET_CRTC_CRC32, &mut v1)?;
    call(fd, DRM_IOCTL_NVIDIA_GET_CRTC_CRC32_V2, &mut v2)?;
    require(
        v2.crc32.compositor_crc32.supported == 1
            && v2.crc32.raster_generator_crc32.supported == 1
            && v2.crc32.output_crc32.supported == 1
            && v2.crc32.compositor_crc32.value == v1.crc32,
    )
}

fn check_unique_id(fd: RawFd, path: &Path, report: &mut Report) -> Option<()> {
    fn query(fd: RawFd) -> Option<u64> {
        let mut value = drm_nvidia_get_drm_file_unique_id_params::default();
        call(fd, DRM_IOCTL_NVIDIA_GET_DRM_FILE_UNIQUE_ID, &mut value)?;
        Some(value.id)
    }

    let first = query(fd)?;
    let repeated = query(fd)?;
    require(first != 0 && first == repeated)?;
    let second = query(open_device(path)?.as_raw_fd())?;
    report.unique_id_1 = first;
    report.unique_id_2 = second;
    require(second != 0 && second != first)
}

fn nvkms<T>(fd: RawFd, cmd: u32, payload: &mut T) -> io::Result<()> {
    nvkms_raw(fd, cmd, ptr::from_mut(payload).cast(), size_of::<T>())
}

fn nvkms_raw(fd: RawFd, cmd: u32, payload: *mut u8, bytes: usize) -> io::Result<()> {
    let mut request = nv_rs_nvkms_ioctl_params {
        cmd,
        size: bytes as u32,
        address: address(payload),
    };
    match send(fd, NVKMS_IOCTL_IOWR, &mut request) {
        0 => Ok(()),
        -1 => Err(io::Error::last_os_error()),
        result => Err(io::Error::other(format!(
            "unexpected NVKMS ioctl result {result}"
        ))),
    }
}

fn read_u32(payload: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes(payload[offset..][..4].try_into().expect("u32 field"))
}

struct ModesetDevice {
    handle: u32,
    heads: u32,
    display: u32,
}

fn allocate_modeset_device(fd: RawFd, gpu_id: u32) -> Option<ModesetDevice> {
    let mut payload = [0; 1512];
    let version = b"580.178.04\0";
    payload[..version.len()].copy_from_slice(version);
    payload[32..36].copy_from_slice(&gpu_id.to_ne_bytes());
    payload[624..628].copy_from_slice(&u32::MAX.to_ne_bytes());
    nvkms(fd, 0, &mut payload).ok()?;
    let device = read_u32(&payload, 628);
    require(read_u32(&payload, 624) == 0 && device != 0)?;
    Some(ModesetDevice {
        handle: device,
        heads: read_u32(&payload, 636),
        display: read_u32(&payload, 644),
    })
}

fn check_surface_grant(
    owner: RawFd,
    path: &Path,
    gpu_id: u32,
    device: u32,
    surface: u32,
) -> Option<()> {
    let grant_file = open_device(path)?;
    let peer_file = open_device(path)?;
    let peer = peer_file.as_raw_fd();
    let grant = grant_file.as_raw_fd();
    let peer_device = allocate_modeset_device(peer, gpu_id)?.handle;
    let mut grant_payload = [device, surface, grant as u32, 0];
    nvkms(owner, 19, &mut grant_payload).ok()?;
    require(nvkms(grant, 19, &mut grant_payload).err()?.raw_os_error() == Some(EINVAL as i32))?;

    let mut acquire = [grant as u32, 0, 0];
    nvkms(peer, 20, &mut acquire).ok()?;
    require(acquire[1] == peer_device && acquire[2] != 0)?;
    nvkms(peer, 21, &mut [acquire[1], acquire[2], 0]).ok()
}

fn readonly_nvkms_ioctl(fd: RawFd, cmd: u32, payload: &[u32]) -> Option<io::Result<()>> {
    let bytes = size_of_val(payload);
    let mapping = Mapping::new(bytes, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)?;
    // The mapping stays live and readable until the ioctl completes.
    unsafe {
        ptr::copy_nonoverlapping(payload.as_ptr().cast(), mapping.start, bytes);
        require(mprotect(mapping.start.cast(), bytes, PROT_READ as c_int) == 0)?;
    }
    Some(nvkms_raw(fd, cmd, mapping.start, bytes))
}

fn check_nvkms_permissions(owner: RawFd, path: &Path, gpu: u32, device: u32) -> Option<()> {
    const EPERM: i32 = 1;
    const EFAULT: i32 = 14;
    const EOPNOTSUPP: i32 = 95;
    const FLIPPING: u32 = 1;
    const MODESET: u32 = 2;
    const SUB_OWNER: u32 = 3;
    fn denied(result: io::Result<()>, errno: i32) -> Option<()> {
        require(result.err()?.raw_os_error() == Some(errno))
    }
    fn grant_payload(fd: RawFd, device: u32, kind: u32) -> [u32; 36] {
        let mut payload = [0; 36];
        payload[..3].copy_from_slice(&[fd as u32, device, kind]);
        payload[3] = u32::from_ne_bytes([3, 0, 0, 0]);
        payload[35] = u32::MAX;
        payload
    }
    fn acquire_payload(fd: RawFd) -> [u32; 35] {
        let mut payload = [0; 35];
        payload[0] = fd as u32;
        payload
    }

    let mut set_mode = vec![0_u32; 171_936 / 4];
    set_mode[2] = 1;
    let mut check_set_mode = |fd, device, commit, expected| {
        set_mode[0] = device;
        set_mode[1] = commit;
        denied(
            nvkms_raw(
                fd,
                9,
                set_mode.as_mut_ptr().cast(),
                size_of_val(&set_mode[..]),
            ),
            expected,
        )
    };
    let peer_file = open_device(path)?;
    let peer = peer_file.as_raw_fd();
    let peer_device = allocate_modeset_device(peer, gpu)?.handle;
    let grant_file = open_device(path)?;
    let grant = grant_file.as_raw_fd();
    let mut payload = grant_payload(grant, peer_device, SUB_OWNER);
    denied(nvkms(peer, 40, &mut payload), EPERM)?;
    check_set_mode(peer, peer_device, 0, EPERM)?;
    denied(nvkms_flip(peer, peer_device, 1, true), EPERM)?;
    nvkms(owner, 38, &mut [device, 0]).ok()?;
    check_set_mode(owner, device, 0, EOPNOTSUPP)?;
    check_set_mode(owner, device, 1, EOPNOTSUPP)?;
    denied(nvkms_flip(owner, device, 1, true), EOPNOTSUPP)?;
    denied(nvkms_flip(owner, device, 1, false), EINVAL as i32)?;
    denied(nvkms_flip(owner, device, 0, true), EINVAL as i32)?;

    let flip_grant = open_device(path)?;
    let recipient = open_device(path)?;
    let flipper = recipient.as_raw_fd();
    let flip_device = allocate_modeset_device(flipper, gpu)?.handle;
    let mut flip_permission = grant_payload(flip_grant.as_raw_fd(), device, FLIPPING);
    nvkms(owner, 40, &mut flip_permission).ok()?;
    nvkms(flipper, 41, &mut acquire_payload(flip_grant.as_raw_fd())).ok()?;
    denied(nvkms_flip(flipper, flip_device, 1, true), EOPNOTSUPP)?;
    check_set_mode(flipper, flip_device, 1, EPERM)?;

    payload[1] = device;
    denied(readonly_nvkms_ioctl(owner, 40, &payload)?, EFAULT)?;
    nvkms(owner, 40, &mut payload).ok()?;
    require(payload[35] == 0)?;
    denied(nvkms(grant, 0, &mut [0u8; 1512]), EINVAL as i32)?;

    let mut acquisition = acquire_payload(grant);
    denied(readonly_nvkms_ioctl(peer, 41, &acquisition)?, EFAULT)?;
    nvkms(peer, 41, &mut acquisition).ok()?;
    require(acquisition[1] == peer_device && acquisition[2] == SUB_OWNER)?;
    require(acquisition[3] == payload[3] && acquisition[4..].iter().all(|word| *word == 0))?;
    denied(nvkms(peer, 41, &mut acquisition), EINVAL as i32)?;
    check_set_mode(peer, peer_device, 1, EOPNOTSUPP)?;
    denied(nvkms_flip(peer, peer_device, 1, true), EOPNOTSUPP)?;

    let delegate_file = open_device(path)?;
    let delegate = delegate_file.as_raw_fd();
    let mut delegation = grant_payload(delegate, peer_device, SUB_OWNER);
    denied(nvkms(peer, 40, &mut delegation), EPERM)?;
    delegation[2] = MODESET;
    nvkms(peer, 40, &mut delegation).ok()?;

    let mut revoke = [0u32; 36];
    revoke[0] = device;
    revoke[1] = 1 << SUB_OWNER;
    revoke[2] = u32::MAX;
    revoke[35] = u32::MAX;
    nvkms(owner, 42, &mut revoke).ok()?;
    require(revoke[35] == 0)?;
    check_set_mode(peer, peer_device, 1, EPERM)?;
    denied(nvkms_flip(peer, peer_device, 1, true), EPERM)?;
    let next_file = open_device(path)?;
    let next = next_file.as_raw_fd();
    denied(
        nvkms(peer, 40, &mut grant_payload(next, peer_device, MODESET)),
        EPERM,
    )?;

    nvkms(peer, 1, &mut [peer_device, 0]).ok()?;
    denied(
        nvkms(owner, 41, &mut acquire_payload(delegate)),
        EINVAL as i32,
    )?;
    nvkms(owner, 39, &mut [device, 0]).ok()
}

fn nvkms_flip(fd: RawFd, device: u32, count: u32, have_heads: bool) -> io::Result<()> {
    let heads = [0_u64; 2];
    let mut payload = [0_u8; 3112];
    payload[..4].copy_from_slice(&device.to_ne_bytes());
    if have_heads {
        payload[8..16].copy_from_slice(&(heads.as_ptr() as u64).to_ne_bytes());
    }
    payload[16..20].copy_from_slice(&count.to_ne_bytes());
    nvkms(fd, 15, &mut payload)
}

fn check_nvkms_groups(
    owner: RawFd,
    path: &Path,
    gpu: u32,
    device: &ModesetDevice,
    surface: u32,
) -> Option<()> {
    const EPERM: i32 = 1;
    const EBADF: i32 = 9;
    const EFAULT: i32 = 14;
    const ENOSPC: i32 = 28;
    const EOPNOTSUPP: i32 = 95;

    fn expect(result: io::Result<()>, errno: i32) -> Option<()> {
        require(result.err()?.raw_os_error() == Some(errno))
    }

    let handle = device.handle;
    let mut fifo = [handle, surface, u32::MAX];
    expect(nvkms(owner, 44, &mut fifo), EOPNOTSUPP)?;
    require(fifo[2] == u32::MAX)?;
    expect(nvkms(owner, 44, &mut [handle, u32::MAX, 0]), EINVAL as i32)?;
    expect(nvkms(owner, 45, &mut [handle, 1, 0]), EINVAL as i32)?;

    let mut allocation = [0_u32; 10];
    allocation[0] = handle;
    allocation[1] = u32::from(device.heads != 0);
    expect(nvkms(owner, 46, &mut allocation), EPERM)?;
    nvkms(owner, 38, &mut [handle, 0]).ok()?;
    allocation[2] = 1; // A mask for a display outside the advertised set.
    expect(nvkms(owner, 46, &mut allocation), EINVAL as i32)?;
    allocation[2] = 0;
    expect(readonly_nvkms_ioctl(owner, 46, &allocation)?, EFAULT)?;

    // Fill the registry to prove the failed reply returned its slot.
    let mut groups = [0_u32; 32];
    for group in &mut groups {
        nvkms(owner, 46, &mut allocation).ok()?;
        *group = allocation[9];
        require(*group != 0)?;
    }
    expect(nvkms(owner, 46, &mut allocation), ENOSPC)?;
    let group = groups[0];
    for &extra in &groups[1..] {
        nvkms(owner, 47, &mut [handle, extra, u32::MAX]).ok()?;
    }

    let mut join = [0_u32; 642];
    let mut leave = [0_u32; 258];
    expect(nvkms(owner, 48, &mut join), EINVAL as i32)?;
    join[0] = 1;
    leave[0] = 64;
    expect(nvkms(owner, 48, &mut join), EOPNOTSUPP)?;
    expect(nvkms(owner, 49, &mut leave), EOPNOTSUPP)?;
    leave[0] += 1;
    expect(nvkms(owner, 49, &mut leave), EINVAL as i32)?;
    expect(
        nvkms(owner, 50, &mut [handle, group, 0, 0, 0, 0, 0, 0]),
        EOPNOTSUPP,
    )?;

    let peer_file = open_device(path)?;
    let peer = peer_file.as_raw_fd();
    let peer_handle = allocate_modeset_device(peer, gpu)?.handle;
    let grant_file = open_device(path)?;
    let grant_fd = grant_file.as_raw_fd() as u32;
    let mut grant = [handle, group, grant_fd, u32::MAX];
    let mut acquire = [grant_fd, u32::MAX, u32::MAX];
    expect(nvkms(peer, 52, &mut [u32::MAX, 0, 0]), EBADF)?;
    expect(readonly_nvkms_ioctl(owner, 51, &grant)?, EFAULT)?;
    expect(nvkms(peer, 52, &mut acquire), EINVAL as i32)?;
    nvkms(owner, 51, &mut grant).ok()?;
    require(grant[3] == 0)?;
    expect(nvkms(peer, 41, &mut [grant_fd, 0, 0]), EINVAL as i32)?;
    expect(readonly_nvkms_ioctl(peer, 52, &acquire)?, EFAULT)?;
    nvkms(peer, 52, &mut acquire).ok()?;
    require(acquire[1] == peer_handle && acquire[2] != 0 && acquire[2] != group)?;
    let acquired = acquire[2];
    expect(nvkms(peer, 52, &mut acquire), EINVAL as i32)?;
    expect(nvkms(owner, 53, &mut [handle, acquired, 0]), EINVAL as i32)?;
    let mut release = [peer_handle, acquired, u32::MAX];
    nvkms(peer, 53, &mut release).ok()?;
    require(release[2] == 0)?;
    expect(nvkms(peer, 53, &mut release), EINVAL as i32)?;

    // Owner release tears down both the allocation and any unconsumed grant.
    let pending = open_device(path)?;
    let pending_fd = pending.as_raw_fd() as u32;
    nvkms(owner, 51, &mut [handle, group, pending_fd, u32::MAX]).ok()?;
    nvkms(owner, 39, &mut [handle, 0]).ok()?;
    expect(nvkms(peer, 52, &mut [pending_fd, 0, 0]), EINVAL as i32)?;
    nvkms(owner, 38, &mut [handle, 0]).ok()?;
    expect(nvkms(owner, 47, &mut [handle, group, 0]), EINVAL as i32)?;
    nvkms(owner, 46, &mut allocation).ok()?;
    let mut free = [handle, allocation[9], u32::MAX];
    nvkms(owner, 47, &mut free).ok()?;
    require(free[2] == 0)?;
    nvkms(owner, 39, &mut [handle, 0]).ok()
}

fn check_nvkms_display_controls(fd: RawFd, device: &ModesetDevice, surface: u32) -> Option<()> {
    const EPERM: i32 = 1;
    const EBUSY: i32 = 16;
    const EFAULT: i32 = 14;
    const EOPNOTSUPP: i32 = 95;
    fn expect(result: io::Result<()>, errno: i32) -> Option<()> {
        require(result.err()?.raw_os_error() == Some(errno))
    }
    let handles = [device.handle, device.display];
    let mut cursor = [0_u32; 13];
    cursor[..2].copy_from_slice(&handles);
    cursor[3] = surface;
    expect(nvkms(fd, 10, &mut cursor), EOPNOTSUPP)?;
    cursor[3] = u32::MAX;
    expect(nvkms(fd, 10, &mut cursor), EINVAL as i32)?;
    cursor[3] = 0;
    expect(nvkms(fd, 10, &mut cursor), EOPNOTSUPP)?;
    cursor[2] = device.heads;
    expect(nvkms(fd, 10, &mut cursor), EINVAL as i32)?;

    let [x0, x1] = (-5_i16).to_ne_bytes();
    let [y0, y1] = 17_i16.to_ne_bytes();
    let position = u32::from_ne_bytes([x0, x1, y0, y1]);
    let mut point = [handles[0], handles[1], 0, position, u32::MAX];
    expect(nvkms(fd, 11, &mut point), EPERM)?;
    nvkms(fd, 38, &mut [device.handle, 0]).ok()?;
    let cursor_result = nvkms(fd, 11, &mut point);
    // A physical cursor channel can accept the move or be temporarily busy.
    // The virtual guest returns EOPNOTSUPP without modifying the reply.
    match cursor_result {
        Ok(()) => require(point[4] == 0)?,
        Err(error) => require(
            matches!(error.raw_os_error(), Some(EBUSY | EOPNOTSUPP)) && point[4] == u32::MAX,
        )?,
    }
    nvkms(fd, 39, &mut [device.handle, 0]).ok()?;

    let mut lut = [0_u32; 18];
    lut[..2].copy_from_slice(&handles);
    expect(nvkms(fd, 12, &mut lut), EOPNOTSUPP)?;
    expect(
        nvkms(fd, 13, &mut [handles[0], handles[1], 0, 0, 0]),
        EOPNOTSUPP,
    )?;
    let mut idle = [0_u32; 9];
    idle[..3].copy_from_slice(&[handles[0], handles[1], 1]);
    expect(nvkms(fd, 14, &mut idle), EOPNOTSUPP)?;
    idle[2] = 0;
    expect(nvkms(fd, 14, &mut idle), EINVAL as i32)?;

    let mut interest = [handles[0], handles[1], 1, 0, u32::MAX];
    expect(readonly_nvkms_ioctl(fd, 16, &interest)?, EFAULT)?;
    nvkms(fd, 16, &mut interest).ok()?;
    require(interest[4] == 0)?;
    interest[3] = 1;
    expect(nvkms(fd, 16, &mut interest), EOPNOTSUPP)?;

    let mut crc = [u32::MAX; 9];
    crc[..3].copy_from_slice(&[handles[0], handles[1], 0]);
    expect(readonly_nvkms_ioctl(fd, 43, &crc)?, EFAULT)?;
    nvkms(fd, 43, &mut crc).ok()?;
    require(crc[3..].iter().all(|&value| value == 0))?;
    crc[2] = device.heads;
    expect(nvkms(fd, 43, &mut crc), EINVAL as i32)
}

fn check_nvkms_connector_queries(fd: RawFd, device: &ModesetDevice) -> Option<()> {
    const REPLY: usize = 0x818;
    const EDID: usize = REPLY + 0xd1;
    const NAME: &[u8] = b"Rust NVKMS";
    let head = [device.handle, device.display];
    let mut display = [0_u32; 43];
    display[..2].copy_from_slice(&head);
    nvkms(fd, 2, &mut display).ok()?;
    let handle = display[7];
    require(display[6] != 0 && handle != 0)?;

    let mut connector = [u32::MAX; 11];
    connector[..3].copy_from_slice(&[head[0], head[1], handle]);
    nvkms(fd, 3, &mut connector).ok()?;
    let dpy = connector[3];
    require(dpy != 0 && display[2] & dpy != 0)?;
    let tags = connector[4].to_ne_bytes();
    require(tags[1..] == [0, 1, 0])?;
    require(connector[5] == connector[7] && connector[5] == connector[9])?;
    require(matches!(
        (connector[6], connector[8], tags[0]),
        (0, 3, 0 | 1) | (1, 0, 0) | (3 | 6, 2, 0)
    ))?;
    require(connector[10] == 0)?;
    let mut detection = [head[0], head[1], handle, u32::MAX, u32::MAX];
    nvkms(fd, 4, &mut detection).ok()?;
    require(detection[3].to_ne_bytes() == [1, 0, 0, 0] && detection[4] == 0)?;

    let mut static_data = [u32::MAX; 23];
    static_data[..3].copy_from_slice(&[head[0], head[1], dpy]);
    nvkms(fd, 5, &mut static_data).ok()?;
    require(static_data[3] == handle && static_data[4..].iter().all(|word| *word == 0))?;

    let mut dynamic = [0_u8; 37160];
    for (index, value) in [head[0], head[1], dpy].into_iter().enumerate() {
        dynamic[index * 4..index * 4 + 4].copy_from_slice(&value.to_ne_bytes());
    }
    nvkms(fd, 6, &mut dynamic).ok()?;
    require(read_u32(&dynamic, REPLY + 0x80) == 1_620_000)?;

    let mut override_edid = [0_u8; 128];
    override_edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    override_edid[21..23].copy_from_slice(&[52, 31]);
    override_edid[57] = 0xfc;
    override_edid[59..59 + NAME.len()].copy_from_slice(NAME);
    override_edid[59 + NAME.len()] = b'\n';
    override_edid[127] = 0_u8.wrapping_sub(
        override_edid
            .iter()
            .fold(0_u8, |sum, byte| sum.wrapping_add(*byte)),
    );
    dynamic[12] = 1;
    dynamic[14] = 1;
    dynamic[20..22].copy_from_slice(&128_u16.to_ne_bytes());
    dynamic[22..150].copy_from_slice(&override_edid);
    dynamic[REPLY..].fill(0xff);
    nvkms(fd, 6, &mut dynamic).ok()?;
    require(&dynamic[REPLY..REPLY + NAME.len()] == NAME && dynamic[REPLY + NAME.len()] == 0)?;
    require(dynamic[REPLY + 0x84] == 1 && dynamic[REPLY + 0x86..REPLY + 0x88] == [31, 52])?;
    require(dynamic[EDID - 3..EDID - 1] == 128_u16.to_ne_bytes() && dynamic[EDID - 1] == 1)?;
    require(
        dynamic[EDID..EDID + 128] == override_edid
            && dynamic[EDID + 128..].iter().all(|byte| *byte == 0),
    )?;

    // Disconnection wins over forced connection. Ignored and malformed EDIDs
    // also clear the full EDID reply while preserving the reported connection.
    for (force_off, ignore, corrupt, connected) in [(1, 0, 0, 0), (0, 1, 0, 1), (0, 0, 1, 1)] {
        dynamic[13] = force_off;
        dynamic[15] = ignore;
        dynamic[149] = override_edid[127] ^ corrupt;
        nvkms(fd, 6, &mut dynamic).ok()?;
        require(
            dynamic[REPLY + 0x84] == connected && dynamic[EDID - 3..].iter().all(|byte| *byte == 0),
        )?;
    }
    dynamic[20..22].copy_from_slice(&127_u16.to_ne_bytes());
    require(nvkms(fd, 6, &mut dynamic).err()?.raw_os_error() == Some(EINVAL as i32))?;
    connector[2] = u32::MAX;
    require(nvkms(fd, 3, &mut connector).err()?.raw_os_error() == Some(EINVAL as i32))?;
    detection[1] = 2;
    require(nvkms(fd, 4, &mut detection).err()?.raw_os_error() == Some(EINVAL as i32))?;
    static_data[0] = 0;
    require(nvkms(fd, 5, &mut static_data).err()?.raw_os_error() == Some(EINVAL as i32))
}

fn check_nvkms_attributes(fd: RawFd, device: &ModesetDevice) -> Option<()> {
    const EPERM: i32 = 1;
    const EFAULT: i32 = 14;
    const EOPNOTSUPP: i32 = 95;
    fn expect(result: io::Result<()>, errno: i32) -> Option<()> {
        require(result.err()?.raw_os_error() == Some(errno))
    }
    fn int64(words: &[u32]) -> i64 {
        let [a, b, c, d] = words[0].to_ne_bytes();
        let [e, f, g, h] = words[1].to_ne_bytes();
        i64::from_ne_bytes([a, b, c, d, e, f, g, h])
    }
    fn set_words(prefix: [u32; 4], value: i64) -> [u32; 8] {
        let [a, b, c, d, e, f, g, h] = value.to_ne_bytes();
        [
            prefix[0],
            prefix[1],
            prefix[2],
            prefix[3],
            u32::from_ne_bytes([a, b, c, d]),
            u32::from_ne_bytes([e, f, g, h]),
            u32::MAX,
            u32::MAX,
        ]
    }
    let (handle, display) = (device.handle, device.display);
    let mut query = [0_u32; 43];
    query[..2].copy_from_slice(&[handle, display]);
    nvkms(fd, 2, &mut query).ok()?;
    require(query[6] != 0)?;
    let mut connector = [0_u32; 11];
    connector[..3].copy_from_slice(&[handle, display, query[7]]);
    nvkms(fd, 3, &mut connector).ok()?;
    let dpy = connector[3];
    let signal = match connector[6] {
        6 | 3 => 1,
        1 => 0,
        _ => 2,
    };
    let mut get = [handle, display, dpy, 19, u32::MAX, u32::MAX];
    nvkms(fd, 23, &mut get).ok()?;
    require(int64(&get[4..]) == signal)?;
    expect(readonly_nvkms_ioctl(fd, 23, &get)?, EFAULT)?;
    expect(
        nvkms(fd, 22, &mut set_words([handle, display, dpy, 19], signal)),
        EPERM,
    )?;

    let mut valid = [u32::MAX; 10];
    valid[..4].copy_from_slice(&[handle, display, dpy, 10]);
    nvkms(fd, 24, &mut valid).ok()?;
    require(valid[4].to_ne_bytes() == [1, 1, 0, 0] && valid[5] == 3)?;
    require(int64(&valid[6..8]) == -1024 && int64(&valid[8..10]) == 1023)?;
    expect(
        nvkms(fd, 22, &mut set_words([handle, display, dpy, 10], -1025)),
        EINVAL as i32,
    )?;
    expect(
        nvkms(fd, 22, &mut set_words([handle, display, dpy, 10], -1024)),
        EOPNOTSUPP,
    )?;
    get[3] = 10;
    nvkms(fd, 23, &mut get).ok()?;
    require(int64(&get[4..]) == 0)?;
    get[2] = 0;
    expect(nvkms(fd, 23, &mut get), EINVAL as i32)?;

    let mut values = [u32::MAX; 10];
    values[..3].copy_from_slice(&[handle, display, 0]);
    nvkms(fd, 27, &mut values).ok()?;
    require(
        values[4].to_ne_bytes() == [1, 0, 0, 0]
            && values[5] == 1
            && values[6..].iter().all(|&word| word == 0),
    )?;
    expect(
        nvkms(fd, 25, &mut set_words([handle, display, 0, 0], 0)),
        EPERM,
    )?;
    values[2] = 1;
    nvkms(fd, 27, &mut values).ok()?;
    require(
        values[4].to_ne_bytes() == [1, 1, 0, 0] && values[5] == 3 && int64(&values[8..]) == 255,
    )?;
    expect(readonly_nvkms_ioctl(fd, 27, &values)?, EFAULT)?;
    expect(
        nvkms(fd, 25, &mut set_words([handle, display, 1, 0], 256)),
        EINVAL as i32,
    )?;
    expect(
        nvkms(fd, 25, &mut set_words([handle, display, 1, 0], 255)),
        EOPNOTSUPP,
    )?;
    let mut get_display = [handle, display, 1, u32::MAX, u32::MAX, u32::MAX];
    nvkms(fd, 26, &mut get_display).ok()?;
    require(get_display[3] == u32::MAX && int64(&get_display[4..]) == 0)?;
    get_display[2] = u32::MAX;
    expect(nvkms(fd, 26, &mut get_display), EINVAL as i32)?;

    // 580 ABI: export VRR, sync objects, FlipLock and the unregistered
    // vblank semaphore fail with EINVAL. Command 59 arms a real waiter below.
    for (command, size, expected) in [
        (35, 32, EOPNOTSUPP),
        (36, 24, EOPNOTSUPP),
        (37, 1196, EOPNOTSUPP),
        (54, 24, EOPNOTSUPP),
        (55, 16, EOPNOTSUPP),
        (56, 12, EINVAL as i32),
        (57, 20, EINVAL as i32),
        (58, 20, EINVAL as i32),
        (60, 328, EINVAL as i32),
        (61, 32, EINVAL as i32),
        (62, 16, EINVAL as i32),
        (63, 16, EINVAL as i32), // A peer may not accelerate an owner's controls.
    ] {
        let mut payload = vec![0_u32; size / 4];
        payload[0] = handle;
        if command != 56 {
            payload[1] = display;
        }
        if command == 60 {
            payload[3] = 1; // group
        }
        expect(
            nvkms_raw(fd, command, payload.as_mut_ptr().cast(), size),
            expected,
        )?;
        payload[0] = 0;
        expect(
            nvkms_raw(fd, command, payload.as_mut_ptr().cast(), size),
            EINVAL as i32,
        )?;
    }
    nvkms(fd, 38, &mut [handle, 0]).ok()?;
    let accel = nvkms(fd, 63, &mut [handle, display, 1, 0]);
    nvkms(fd, 39, &mut [handle, 0]).ok()?;
    accel.ok()?;
    let mut signal = [handle, 7, u32::MAX];
    nvkms(fd, 64, &mut signal).ok()?;
    require(signal == [handle, 7, u32::MAX])?;
    readonly_nvkms_ioctl(fd, 64, &signal)?.ok()
}

fn check_nvkms_modes(fd: RawFd, device: &ModesetDevice) -> Option<()> {
    const INDEX_REPLY: usize = 208;
    const MODE_REPLY: usize = 288;
    const TIMING: usize = 192;
    const EFAULT: i32 = 14;
    fn put_u32(buf: &mut [u8], at: usize, value: u32) {
        buf[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    }
    fn read_u16(buf: &[u8], at: usize) -> u16 {
        u16::from_ne_bytes(buf[at..at + 2].try_into().expect("u16 field"))
    }
    fn read_u64(buf: &[u8], at: usize) -> u64 {
        u64::from_ne_bytes(buf[at..at + 8].try_into().expect("u64 field"))
    }
    fn check_explicit(fd: RawFd, request: &mut [u8; 640], valid: u8) -> Option<()> {
        request[MODE_REPLY..].fill(0xff);
        nvkms(fd, 8, request).ok()?;
        require(request[MODE_REPLY] == valid && request[MODE_REPLY + 1..].iter().all(|&b| b == 0))
    }

    let mut display = [0_u32; 43];
    display[..2].copy_from_slice(&[device.handle, device.display]);
    nvkms(fd, 2, &mut display).ok()?;
    let dpy = 1_u32.checked_shl(display[2].trailing_zeros())?;
    let ids = [device.handle, device.display, dpy];

    let mut index = [0_u8; 720];
    let mut request = [0_u8; 640];
    for (slot, value) in ids.into_iter().enumerate() {
        put_u32(&mut index, slot * 4, value);
        put_u32(&mut request, slot * 4, value);
    }
    nvkms(fd, 7, &mut index).ok()?;
    require(index[INDEX_REPLY..INDEX_REPLY + 2] == [0, 1])?;
    let reply = &index[INDEX_REPLY..];
    let mode = &reply[8..56];
    let clock_hz = read_u64(mode, 0);
    let htotal = u64::from(read_u16(mode, 18));
    let vtotal = u64::from(read_u16(mode, 28));
    let width = read_u16(mode, 12);
    let height = read_u16(mode, 22);
    let refresh = read_u32(mode, 8);
    require(clock_hz != 0 && htotal != 0 && vtotal != 0 && read_u32(reply, 304) == 1)?;
    let name = format!("{width}x{height}");
    let description = format!(
        "{width}x{height}@{}.{:03}Hz",
        refresh / 1000,
        refresh % 1000
    );
    require(
        reply[56..88]
            .strip_prefix(name.as_bytes())?
            .iter()
            .all(|&b| b == 0),
    )?;
    require(
        reply[237..301]
            .strip_prefix(description.as_bytes())?
            .iter()
            .all(|&b| b == 0),
    )?;
    request[TIMING..TIMING + 48].copy_from_slice(mode);
    check_explicit(fd, &mut request, 1)?;

    let horizontal = (clock_hz / htotal) as u32;
    let pixels = htotal * vtotal;
    let nominal = if mode[34] == 0 {
        clock_hz
    } else {
        clock_hz * 2
    };
    let vertical = ((nominal * 1000 + pixels / 2) / pixels) as u32;
    // Inclusive singleton ranges pass. A missed range rejects an existing
    // candidate, while an out-of-range index sets the end-of-list bit.
    for (offset, hz) in [(28, horizontal), (100, vertical)] {
        put_u32(&mut request, offset + 4, 1);
        put_u32(&mut request, offset + 8, hz);
        put_u32(&mut request, offset + 12, hz);
        put_u32(&mut index, offset + 4, 1);
        put_u32(&mut index, offset + 8, hz);
        put_u32(&mut index, offset + 12, hz);
    }
    check_explicit(fd, &mut request, 1)?;
    nvkms(fd, 7, &mut index).ok()?;
    require(index[INDEX_REPLY..INDEX_REPLY + 2] == [0, 1])?;
    put_u32(&mut index, 108, vertical + 1);
    put_u32(&mut index, 112, vertical + 1);
    nvkms(fd, 7, &mut index).ok()?;
    require(index[INDEX_REPLY..].iter().all(|&b| b == 0))?;
    put_u32(&mut index, 104, 9);
    nvkms(fd, 7, &mut index).ok()?;
    require(index[INDEX_REPLY..].iter().all(|&b| b == 0))?;
    put_u32(&mut index, 188, u32::MAX);
    nvkms(fd, 7, &mut index).ok()?;
    require(index[INDEX_REPLY] == 1 && index[INDEX_REPLY + 1..].iter().all(|&b| b == 0))?;

    put_u32(&mut request, 172, 2);
    put_u32(&mut request, 176, 512);
    check_explicit(fd, &mut request, 1)?;
    put_u32(&mut request, 176, 513);
    check_explicit(fd, &mut request, 0)?;
    put_u32(&mut request, 176, 512);

    // Copy-to-user faults remain an errno and invalid device/display headers
    // never look up or validate timings.
    let mut readonly = [0_u32; 160];
    for (word, bytes) in readonly.iter_mut().zip(request.chunks_exact(4)) {
        *word = u32::from_ne_bytes(bytes.try_into().ok()?);
    }
    let error = readonly_nvkms_ioctl(fd, 8, &readonly)?
        .err()?
        .raw_os_error()?;
    require(error == EFAULT)?;
    put_u32(&mut request, 4, 2);
    require(nvkms(fd, 8, &mut request).err()?.raw_os_error() == Some(EINVAL as i32))?;
    require(nvkms(fd, 7, &mut [0_u8; 719]).err()?.raw_os_error() == Some(EINVAL as i32))
}

fn check_nvkms_events(owner: RawFd, path: &Path, gpu: u32, device: &ModesetDevice) -> Option<()> {
    const EFAULT: i32 = 14;
    const EOPNOTSUPP: i32 = 95;
    fn ready(fd: RawFd, timeout: i32, expected: bool) -> Option<()> {
        let mut poll_fd = pollfd {
            fd,
            events: POLLIN as i16,
            revents: 0,
        };
        let count = unsafe { poll(&mut poll_fd, 1, timeout) };
        require(count == i32::from(expected) && (poll_fd.revents & POLLIN as i16 != 0) == expected)
    }
    fn notify(device: &ModesetDevice, fd: RawFd) -> [u32; 5] {
        [device.handle, device.display, 0, fd as u32, u32::MAX]
    }

    require(device.heads > 0 && device.display != 0)?;
    let mut query = [0u32; 43];
    query[..2].copy_from_slice(&[device.handle, device.display]);
    nvkms(owner, 2, &mut query).ok()?;
    require(query[2] != 0 && query[6] != 0 && query[7] == 1)?;
    let mut interest = [0, u32::MAX];
    nvkms(owner, 33, &mut interest).ok()?;
    require(interest[1] == 0)?;
    require(nvkms(owner, 33, &mut [1, 0]).err()?.raw_os_error() == Some(EOPNOTSUPP))?;
    require(nvkms(owner, 33, &mut [0x40, 0]).err()?.raw_os_error() == Some(EINVAL as i32))?;

    let target = open_device(path)?;
    let event_fd = target.as_raw_fd();
    let mut clear = [event_fd as u32, u32::MAX];
    let error = nvkms(owner, 34, &mut clear).err()?.raw_os_error()?;
    require(error == EINVAL as i32)?;
    ready(event_fd, 0, false)?;

    let mut arm = notify(device, event_fd);
    let error = readonly_nvkms_ioctl(owner, 59, &arm)?
        .err()?
        .raw_os_error()?;
    require(error == EFAULT)?;
    ready(event_fd, 40, false)?;
    let error = nvkms(owner, 34, &mut clear).err()?.raw_os_error()?;
    require(error == EINVAL as i32)?;

    nvkms(owner, 59, &mut arm).ok()?;
    require(arm[4] == 0)?;
    ready(event_fd, 500, true)?;
    ready(event_fd, 0, true)?;

    // Ordinary NVKMS event data is separate from the unicast event bit.
    let mut event_data = [0xffu8; 48];
    nvkms(event_fd, 32, &mut event_data).ok()?;
    require(event_data[8..].iter().all(|byte| *byte == 0))?;
    ready(event_fd, 0, true)?;
    nvkms(event_fd, 34, &mut clear).ok()?;
    require(clear[1] == 0)?;
    ready(event_fd, 40, false)?;

    // Closing an independent NVKMS owner leaves this owner's shared GPU
    // waiter and the DRM display session intact.
    let other = open_device(path)?;
    let other_fd = other.as_raw_fd();
    let other_device = allocate_modeset_device(other_fd, gpu)?;
    let other_event = open_device(path)?;
    nvkms(
        other_fd,
        59,
        &mut notify(&other_device, other_event.as_raw_fd()),
    )
    .ok()?;
    nvkms(owner, 59, &mut notify(device, event_fd)).ok()?;
    nvkms(other_fd, 1, &mut [other_device.handle, 0]).ok()?;
    nvkms(owner, 34, &mut [other_event.as_raw_fd() as u32, 0]).ok()?;
    ready(event_fd, 500, true)?;
    ready(other_event.as_raw_fd(), 60, false)?;
    nvkms(owner, 34, &mut clear).ok()
}

fn check_modeset_ioctl(
    drm_fd: RawFd,
    override_path: Option<&Path>,
    report: &mut Report,
) -> Option<()> {
    let defaults = [
        Path::new("/dev/nvidia-rs-modeset"),
        Path::new("/dev/nvidia-modeset"),
    ];
    let (path, modeset) = override_path
        .as_slice()
        .iter()
        .copied()
        .chain(defaults.into_iter().filter(|_| override_path.is_none()))
        .find_map(|path| open_device(path).map(|file| (path, file)))?;
    let path_bytes = path.as_os_str().as_bytes();
    report.modeset_path = path_bytes[..path_bytes.len().min(63)].to_vec();
    let modeset_path = Path::new(OsStr::from_bytes(&report.modeset_path));
    let fd = modeset.as_raw_fd();
    let allocation = allocate_modeset_device(fd, report.gpu_id)?;
    let device = allocation.handle;
    report.nvkms_connector_queries = check_nvkms_connector_queries(fd, &allocation).is_some();
    report.nvkms_modes = check_nvkms_modes(fd, &allocation).is_some();
    report.nvkms_attributes = check_nvkms_attributes(fd, &allocation).is_some();
    report.nvkms_events =
        check_nvkms_events(fd, modeset_path, report.gpu_id, &allocation).is_some();

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;
    const PITCH: u32 = 256;
    const SIZE: u64 = PITCH as u64 * HEIGHT as u64;
    let gem = Gem::nvkms(drm_fd, SIZE)?;
    let prime = gem.prime()?;
    let result = (|| {
        // Register a single-plane, pitch-linear ARGB8888 surface backed by the dma-buf.
        let mut payload = [0; 152];
        payload[..4].copy_from_slice(&device.to_ne_bytes());
        payload[4] = 1;
        payload[16..20].copy_from_slice(&prime.as_raw_fd().to_ne_bytes());
        payload[32..36].copy_from_slice(&PITCH.to_ne_bytes());
        payload[40..48].copy_from_slice(&SIZE.to_ne_bytes());
        payload[112..116].copy_from_slice(&WIDTH.to_ne_bytes());
        payload[116..120].copy_from_slice(&HEIGHT.to_ne_bytes());
        payload[120..124].copy_from_slice(&1_u32.to_ne_bytes());
        payload[124..128].copy_from_slice(&4_u32.to_ne_bytes());
        nvkms(fd, 17, &mut payload).ok()?;
        let surface = read_u32(&payload, 144);
        require(surface != 0)?;
        report.nvkms_display_controls =
            check_nvkms_display_controls(fd, &allocation, surface).is_some();
        report.nvkms_groups =
            check_nvkms_groups(fd, modeset_path, report.gpu_id, &allocation, surface).is_some();
        check_surface_grant(fd, modeset_path, report.gpu_id, device, surface)?;
        report.nvkms_permissions =
            check_nvkms_permissions(fd, modeset_path, report.gpu_id, device).is_some();
        nvkms(fd, 18, &mut [device, surface, 0, 0]).ok()?;
        nvkms(fd, 1, &mut [device, 0]).ok()?;
        require(nvkms(fd, 0, &mut [0_u8; 64]).err()?.raw_os_error() == Some(EINVAL as i32))
    })();
    drop(modeset);
    drop(prime);
    drop(gem);
    result
}

fn check_drm_permissions(master: File, modeset: &Path, report: &Report) -> Option<()> {
    const EPERM: i32 = 1;
    const MODESET: u32 = 2;
    const SUB_OWNER: u32 = 3;

    let drm = master.as_raw_fd();
    let peer_file = open_device(modeset)?;
    let peer = peer_file.as_raw_fd();
    let device = allocate_modeset_device(peer, report.gpu_id)?.handle;
    let grant_file = open_device(modeset)?;
    let grant = grant_file.as_raw_fd() as u32;
    let display = report.dpy_id;
    require(display != 0)?;
    call(
        drm,
        DRM_IOCTL_NVIDIA_GRANT_PERMISSIONS,
        &mut [grant, display, SUB_OWNER],
    )?;
    let mut acquire = [0u32; 35];
    acquire[0] = grant;
    nvkms(peer, 41, &mut acquire).ok()?;
    require(acquire[1..4] == [device, SUB_OWNER, display])?;

    let delegated_file = open_device(modeset)?;
    let mut delegate = [0u32; 36];
    delegate[..3].copy_from_slice(&[delegated_file.as_raw_fd() as u32, device, MODESET]);
    nvkms(peer, 40, &mut delegate).ok()?;

    let revocable = open_device(modeset)?;
    acquire[0] = revocable.as_raw_fd() as u32;
    call(
        drm,
        DRM_IOCTL_NVIDIA_GRANT_PERMISSIONS,
        &mut [acquire[0], display, MODESET],
    )?;
    call(
        drm,
        DRM_IOCTL_NVIDIA_REVOKE_PERMISSIONS,
        &mut [display, MODESET],
    )?;
    require(nvkms(peer, 41, &mut acquire).err()?.raw_os_error() == Some(EINVAL as i32))?;

    let pending = open_device(modeset)?;
    acquire[0] = pending.as_raw_fd() as u32;
    call(
        drm,
        DRM_IOCTL_NVIDIA_GRANT_PERMISSIONS,
        &mut [acquire[0], display, MODESET],
    )?;
    drop(master);
    require(nvkms(peer, 41, &mut acquire).err()?.raw_os_error() == Some(EINVAL as i32))?;
    let denied = open_device(modeset)?;
    delegate[0] = denied.as_raw_fd() as u32;
    require(nvkms(peer, 40, &mut delegate).err()?.raw_os_error() == Some(EPERM))
}

fn inspect_drm(path: &Path, modeset_path: Option<&Path>, report: &mut Report) -> Option<()> {
    let file = open_device(path)?;
    let fd = file.as_raw_fd();
    report.open_drm = true;
    report.version = check_version(fd, report).is_some();
    report.client_caps = check_client_caps(fd).is_some();
    let _ = resources_and_connector(fd, report);
    if env::var_os("NV_RS_TEST_VBLANK").is_some() {
        report.connector = report.connector && check_vblank(fd, report).is_some();
        eprintln!(
            "NV_RS_VIRTUAL_VBLANK_{}",
            if report.connector { "OK" } else { "FAIL" }
        );
    }
    report.dumb_fb = check_dumb_fb(fd).is_some();
    report.dev_info = check_dev_info(fd, report).is_some();
    report.dmabuf_fence_supported = check_dmabuf_and_fence_supported(fd);
    let _ = check_gem_nvkms_prime_and_semsurf(fd, report);
    report.gem_usermem = check_gem_usermem(fd).is_some();
    report.dpy_conn_roundtrip = check_dpy_conn_roundtrip(fd, report).is_some();
    report.crtc_crc32 = check_crtc_crc32(fd, report.first_crtc_id).is_some();
    report.unique_id = check_unique_id(fd, path, report).is_some();
    report.modeset_ioctl = check_modeset_ioctl(fd, modeset_path, report).is_some();
    let modeset = Path::new(OsStr::from_bytes(&report.modeset_path));
    report.drm_permissions = check_drm_permissions(file, modeset, report).is_some();
    Some(())
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let drm = args.next().filter(|path| !path.is_empty());
    let modeset = args.next().filter(|path| !path.is_empty());
    let path = drm
        .as_deref()
        .map_or(Path::new("/dev/dri/card0"), Path::new);
    let mut report = Report::default();
    let _ = inspect_drm(path, modeset.as_deref().map(Path::new), &mut report);
    if report.print(path) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
