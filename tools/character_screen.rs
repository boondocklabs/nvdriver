// SPDX-License-Identifier: MIT
//! Display GPU-blitted bitmap text on an otherwise idle DRM output.
//! Requires libcuda.so.1 and DRM master access to the display GPU.
//! Glyph copies run in VRAM. The finished frame is read back to fill a DRM dumb buffer.
//! Build with rustc --edition=2024 -O tools/character_screen.rs -o character-screen.
//! Usage: character-screen FONT.psf "TEXT" [SECONDS] [DRM_CARD] [--verify]

mod character_atlas;
#[cfg(not(test))]
mod character_blitter;
#[cfg(not(test))]
#[allow(dead_code)]
mod desktop_drm_abi;
#[cfg(not(test))]
mod probe_library;

#[cfg(not(test))]
mod screen {
    use super::{
        character_atlas::GlyphAtlas, character_blitter::CharacterBlitter, desktop_drm_abi::*,
    };
    use std::{
        env,
        ffi::{c_int, c_ulong, c_void, CString},
        fs::{self, File},
        io,
        os::{fd::AsRawFd, unix::fs::MetadataExt},
        path::Path,
        ptr,
        sync::atomic::{fence, Ordering},
        thread,
        time::Duration,
    };

    const GET_CRTC: c_ulong = 0xc06864a1;
    const GET_ENCODER: c_ulong = 0xc01464a6;
    const CONNECTED: u32 = 1;
    const PREFERRED: u32 = 1 << 3;

    unsafe extern "C" {
        fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
        fn mmap(
            address: *mut c_void,
            bytes: usize,
            protection: c_int,
            flags: c_int,
            fd: c_int,
            offset: i64,
        ) -> *mut c_void;
        fn munmap(address: *mut c_void, bytes: usize) -> c_int;
    }

    #[repr(C)]
    #[derive(Default)]
    struct Encoder {
        id: u32,
        kind: u32,
        crtc_id: u32,
        possible_crtcs: u32,
        possible_clones: u32,
    }

    fn request<T>(file: &File, command: c_ulong, value: &mut T, name: &str) -> Result<(), String> {
        let value = ptr::from_mut(value);
        if unsafe { ioctl(file.as_raw_fd(), command, value) } == 0 {
            Ok(())
        } else {
            Err(format!("{name}: {}", io::Error::last_os_error()))
        }
    }

    fn address<T>(pointer: *mut T) -> u64 {
        pointer.addr() as u64
    }

    fn pci_address(file: &File) -> Result<CString, String> {
        let device = file.metadata().map_err(|e| e.to_string())?.rdev();
        let major = ((device >> 8) & 0xfff) | ((device >> 32) & !0xfff);
        let minor = (device & 0xff) | ((device >> 12) & !0xff);
        let link = fs::canonicalize(format!("/sys/dev/char/{major}:{minor}/device"))
            .map_err(|e| format!("find display GPU: {e}"))?;
        let bdf = link
            .file_name()
            .ok_or("display device has no PCI address")?;
        CString::new(bdf.as_encoded_bytes()).map_err(|_| "invalid display PCI address".into())
    }

    fn route(file: &File) -> Result<(u32, u32, drm_mode_modeinfo), String> {
        let mut res = drm_mode_card_res::default();
        request(
            file,
            DRM_IOCTL_MODE_GETRESOURCES,
            &mut res,
            "get DRM counts",
        )?;
        if res.count_crtcs > 32 || res.count_connectors > 256 {
            return Err("unsupported DRM resource counts".into());
        }
        let mut crtcs = vec![0; res.count_crtcs as usize];
        let mut connectors = vec![0; res.count_connectors as usize];
        res.crtc_id_ptr = address(crtcs.as_mut_ptr());
        res.connector_id_ptr = address(connectors.as_mut_ptr());
        res.count_fbs = 0;
        res.count_encoders = 0;
        request(
            file,
            DRM_IOCTL_MODE_GETRESOURCES,
            &mut res,
            "get DRM resources",
        )?;
        if res.count_crtcs as usize != crtcs.len()
            || res.count_connectors as usize != connectors.len()
        {
            return Err("DRM resources changed during enumeration".into());
        }

        let mut idle = 0u32;
        for (index, &crtc_id) in crtcs.iter().enumerate() {
            let mut crtc = drm_mode_crtc {
                crtc_id,
                ..Default::default()
            };
            request(file, GET_CRTC, &mut crtc, "query CRTC")?;
            if crtc.mode_valid == 0 {
                idle |= 1 << index;
            }
        }
        for connector_id in connectors {
            let mut conn = drm_mode_get_connector {
                connector_id,
                ..Default::default()
            };
            request(
                file,
                DRM_IOCTL_MODE_GETCONNECTOR,
                &mut conn,
                "query connector",
            )?;
            if conn.connection != CONNECTED
                || conn.count_modes == 0
                || conn.count_modes > 256
                || conn.count_encoders > 32
            {
                continue;
            }
            let mut modes = vec![drm_mode_modeinfo::default(); conn.count_modes as usize];
            let mut encoders = vec![0; conn.count_encoders as usize];
            conn.modes_ptr = address(modes.as_mut_ptr());
            conn.encoders_ptr = address(encoders.as_mut_ptr());
            conn.count_props = 0;
            request(
                file,
                DRM_IOCTL_MODE_GETCONNECTOR,
                &mut conn,
                "read connector modes",
            )?;
            if conn.count_modes as usize != modes.len()
                || conn.count_encoders as usize != encoders.len()
            {
                return Err("DRM connector changed during enumeration".into());
            }

            let mut possible = 0;
            let mut active = false;
            for id in encoders {
                let mut encoder = Encoder {
                    id,
                    ..Default::default()
                };
                request(file, GET_ENCODER, &mut encoder, "query encoder routing")?;
                possible |= encoder.possible_crtcs;
                active |= encoder.id == conn.encoder_id && encoder.crtc_id != 0;
            }
            if active || conn.connection != CONNECTED {
                continue;
            }
            let candidates = idle & possible;
            let mode = modes
                .iter()
                .filter(|mode| mode.clock != 0 && mode.hdisplay != 0 && mode.vdisplay != 0)
                .max_by_key(|mode| mode.type_ & PREFERRED);
            if let (Some(&crtc), Some(mode)) =
                (crtcs.get(candidates.trailing_zeros() as usize), mode)
            {
                return Ok((connector_id, crtc, *mode));
            }
        }
        Err("no connected DRM connector has an idle compatible CRTC".into())
    }

    struct Scanout<'a> {
        file: &'a File,
        connector: u32,
        crtc: drm_mode_crtc,
        dumb: drm_mode_create_dumb,
        map: *mut u8,
        bytes: usize,
        active: bool,
    }

    impl<'a> Scanout<'a> {
        fn new(file: &'a File) -> Result<Self, String> {
            let (connector, crtc_id, mode) = route(file)?;
            let mut display = Self {
                file,
                connector,
                crtc: drm_mode_crtc {
                    crtc_id,
                    mode,
                    ..Default::default()
                },
                dumb: drm_mode_create_dumb {
                    width: u32::from(mode.hdisplay),
                    height: u32::from(mode.vdisplay),
                    bpp: 32,
                    ..Default::default()
                },
                map: ptr::null_mut(),
                bytes: 0,
                active: false,
            };
            request(
                file,
                DRM_IOCTL_MODE_CREATE_DUMB,
                &mut display.dumb,
                "allocate scanout memory",
            )?;
            display.bytes =
                usize::try_from(display.dumb.size).map_err(|_| "scanout is too large")?;
            let pitch = display.dumb.pitch as usize;
            let width = display.dumb.width as usize * 4;
            if pitch < width
                || pitch
                    .checked_mul(display.dumb.height as usize)
                    .is_none_or(|size| size > display.bytes)
            {
                return Err("invalid scanout pitch or size".into());
            }
            let mut mapping = drm_mode_map_dumb {
                handle: display.dumb.handle,
                ..Default::default()
            };
            request(
                file,
                DRM_IOCTL_MODE_MAP_DUMB,
                &mut mapping,
                "get scanout mmap offset",
            )?;
            let start = unsafe {
                mmap(
                    ptr::null_mut(),
                    display.bytes,
                    (PROT_READ | PROT_WRITE) as c_int,
                    MAP_SHARED as c_int,
                    file.as_raw_fd(),
                    mapping.offset as i64,
                )
            };
            if start.addr() == usize::MAX {
                return Err(format!("map scanout: {}", io::Error::last_os_error()));
            }
            display.map = start.cast();
            let mut fb = drm_mode_fb_cmd2 {
                width: display.dumb.width,
                height: display.dumb.height,
                pixel_format: NV_DRM_FORMAT_XRGB8888,
                handles: [display.dumb.handle, 0, 0, 0],
                pitches: [display.dumb.pitch, 0, 0, 0],
                ..Default::default()
            };
            request(
                file,
                DRM_IOCTL_MODE_ADDFB2,
                &mut fb,
                "create scanout framebuffer",
            )?;
            display.crtc.fb_id = fb.fb_id;
            Ok(display)
        }

        fn size(&self) -> [usize; 2] {
            [self.dumb.width as usize, self.dumb.height as usize]
        }

        fn show(&mut self, pixels: &[u32]) -> Result<(), String> {
            let [width, height] = self.size();
            if pixels.len() != width * height {
                return Err("rendered frame does not match the scanout size".into());
            }
            for (y, row) in pixels.chunks_exact(width).enumerate() {
                unsafe {
                    ptr::copy_nonoverlapping(
                        row.as_ptr().cast::<u8>(),
                        self.map.add(y * self.dumb.pitch as usize),
                        width * 4,
                    );
                }
            }
            fence(Ordering::SeqCst);
            if !self.active {
                let mut request_crtc = self.crtc;
                request_crtc.set_connectors_ptr = address(&raw mut self.connector);
                request_crtc.count_connectors = 1;
                request_crtc.mode_valid = 1;
                request(
                    self.file,
                    DRM_IOCTL_MODE_SETCRTC,
                    &mut request_crtc,
                    "enable scanout",
                )?;
                self.active = true;
            }
            Ok(())
        }

        fn output_crc(&self) -> Option<u32> {
            let mut args = drm_nvidia_get_crtc_crc32_v2_params {
                crtc_id: self.crtc.crtc_id,
                ..Default::default()
            };
            request(
                self.file,
                DRM_IOCTL_NVIDIA_GET_CRTC_CRC32_V2,
                &mut args,
                "read hardware output CRC",
            )
            .ok()?;
            let crc = args.crc32.output_crc32;
            (crc.supported == 1 && crc.value != 0).then_some(crc.value)
        }

        fn stop(&mut self) -> Result<(), String> {
            if self.active {
                let mut crtc = drm_mode_crtc {
                    crtc_id: self.crtc.crtc_id,
                    ..Default::default()
                };
                request(
                    self.file,
                    DRM_IOCTL_MODE_SETCRTC,
                    &mut crtc,
                    "disable scanout",
                )?;
                self.active = false;
            }
            Ok(())
        }
    }

    impl Drop for Scanout<'_> {
        fn drop(&mut self) {
            let _ = self.stop();
            if self.crtc.fb_id != 0 {
                let _ = request(
                    self.file,
                    DRM_IOCTL_MODE_RMFB,
                    &mut self.crtc.fb_id,
                    "remove framebuffer",
                );
            }
            if !self.map.is_null() {
                unsafe { munmap(self.map.cast(), self.bytes) };
            }
            if self.dumb.handle != 0 {
                let mut handle = drm_mode_destroy_dumb {
                    handle: self.dumb.handle,
                };
                let _ = request(
                    self.file,
                    DRM_IOCTL_MODE_DESTROY_DUMB,
                    &mut handle,
                    "free scanout memory",
                );
            }
        }
    }

    pub fn run() -> Result<(), String> {
        let mut args = env::args().skip(1).collect::<Vec<_>>();
        let verify = args.last().is_some_and(|arg| arg == "--verify");
        if verify {
            args.pop();
        }
        if !(2..=4).contains(&args.len()) {
            return Err(
                "usage: character-screen FONT.psf \"TEXT\" [SECONDS] [DRM_CARD] [--verify]".into(),
            );
        }
        let seconds = args
            .get(2)
            .map_or(Ok(15), |s| s.parse::<u64>())
            .map_err(|_| "invalid duration")?;
        if !(1..=300).contains(&seconds) {
            return Err("duration must be from 1 to 300 seconds".into());
        }
        let font = fs::read(&args[0]).map_err(|e| format!("read PSF2 font: {e}"))?;
        let atlas = GlyphAtlas::parse(&font, 0x00e8_f2ff, 0x0010_1830)?;
        let path = args.get(3).map_or(Path::new("/dev/dri/card0"), Path::new);
        let file = File::options()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        let mut display = Scanout::new(&file)?;
        let [width, height] = display.size();
        let device = pci_address(&file)?;
        let renderer = CharacterBlitter::open(&device, atlas, [width, height])?;
        let (frame, glyphs) = renderer.render(&args[1], [32, 32], verify)?;
        if glyphs == 0 {
            return Err("no drawable glyphs fit in the display mode".into());
        }
        let blank_crc = if verify {
            let (background, _) = renderer.render("", [0, 0], true)?;
            display.show(&background)?;
            thread::sleep(Duration::from_millis(125));
            display.output_crc()
        } else {
            None
        };
        display.show(&frame)?;
        println!(
            "CHARACTER_SCREEN {}x{} glyphs={glyphs} gpu={} seconds={seconds}",
            width,
            height,
            device.to_string_lossy()
        );
        if verify {
            thread::sleep(Duration::from_millis(125));
            if let (Some(blank), Some(text)) = (blank_crc, display.output_crc()) {
                if blank == text {
                    return Err("hardware output CRC stayed unchanged after displaying text".into());
                }
                println!("CHARACTER_SCREEN_OUTPUT_CRC blank={blank:08x} text={text:08x}");
            }
            println!("CHARACTER_SCREEN_VRAM_READBACK_OK");
        }
        thread::sleep(Duration::from_secs(seconds));
        display.stop()?;
        println!("CHARACTER_SCREEN_UNLOAD_OK");
        Ok(())
    }
}

#[cfg(not(test))]
fn main() -> std::process::ExitCode {
    if let Err(error) = screen::run() {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
