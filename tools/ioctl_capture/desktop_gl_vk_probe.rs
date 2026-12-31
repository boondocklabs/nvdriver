// SPDX-License-Identifier: MIT
//! Offscreen GBM/EGL and GLES2 probe with optional Vulkan transfer and compute checks.
//! Build: rustc --edition=2024 -O tools/ioctl_capture/desktop_gl_vk_probe.rs -o target/desktop-gl-vk-probe

#[path = "../probe_library.rs"]
mod probe_library;
#[path = "../vm/vulkan_smoke.rs"]
mod vulkan_smoke;

use probe_library::Library;
use std::{
    env,
    ffi::{c_char, c_int, c_void, CStr},
    fs::OpenOptions,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
    process::ExitCode,
    ptr,
};

unsafe extern "C" {
    fn strerror(errno: c_int) -> *const c_char;
}

type Handle = *mut c_void;
type EglBool = u32;
type EglInt = i32;
type EglAttr = isize;

const DRM_FORMAT_MOD_LINEAR: u64 = 0;
const DRM_FORMAT_MOD_INVALID: u64 = (1u64 << 56) - 1;
const WIDTH: u32 = 256;
const GBM_FORMAT_XRGB8888: u32 = 0x34325258;
const GBM_BO_USE_SCANOUT: u32 = 1;
const GBM_BO_USE_RENDERING: u32 = 1 << 2;
const EGL_NONE: EglInt = 0x3038;
const EGL_PLATFORM_DEVICE_EXT: u32 = 0x313F;
const EGL_PLATFORM_GBM_KHR: u32 = 0x31D7;
const EGL_OPENGL_ES_API: u32 = 0x30A0;
const EGL_VENDOR: EglInt = 0x3053;
const EGL_SYNC_NATIVE_FENCE_ANDROID: u32 = 0x3144;
const CONFIG_ATTRIBUTES: &[EglInt] = &[
    0x3033, 1, // EGL_SURFACE_TYPE, EGL_PBUFFER_BIT
    0x3040, 4, // EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT
    0x3024, 8, // EGL_RED_SIZE
    0x3023, 8, // EGL_GREEN_SIZE
    0x3022, 8, // EGL_BLUE_SIZE
    0x3021, 8, // EGL_ALPHA_SIZE
    EGL_NONE,
];
const PBUFFER_ATTRIBUTES: &[EglInt] = &[0x3057, 64, 0x3056, 64, EGL_NONE];
const CONTEXT_ATTRIBUTES: &[EglInt] = &[0x3098, 2, EGL_NONE];
const GL_COLOR_BUFFER_BIT: u32 = 0x00004000;
const GL_RGBA: u32 = 0x1908;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_RENDERER: u32 = 0x1F01;
const GL_VERSION: u32 = 0x1F02;

// CUDA callers of probe_library keep symbols for the process lifetime. Here
// the table owns a scoped reference, including while symbols are resolved.
struct ScopedLibrary(std::mem::ManuallyDrop<Library>);

impl Drop for ScopedLibrary {
    fn drop(&mut self) {
        // SAFETY: this is the only owner. Loaded function pointers stay inside
        // the table, whose users borrow it through the last call.
        unsafe { std::mem::ManuallyDrop::take(&mut self.0).close() };
    }
}

macro_rules! symbols {
    (
        $name:ident {
            $($field:ident: fn($($param:ty),*) $(-> $ret:ty)? = $required:literal;)*
        } optional {
            $($opt:ident: fn($($opt_param:ty),*) $(-> $opt_ret:ty)? = $symbol:literal;)*
        }
    ) => {
        struct $name {
            _owner: ScopedLibrary,
            $($field: unsafe extern "C" fn($($param),*) $(-> $ret)?,)*
            $($opt: Option<unsafe extern "C" fn($($opt_param),*) $(-> $opt_ret)?>,)*
        }
        impl $name {
            fn load(handle: Library) -> Result<Self, String> {
                let owner = ScopedLibrary(std::mem::ManuallyDrop::new(handle));
                let library = &owner.0;
                Ok(Self {
                    $($field: {
                        let address = library.symbol($required)?;
                        // The driver API fixes the signature paired with this symbol.
                        unsafe { std::mem::transmute(address.as_ptr()) }
                    },)*
                    $($opt: library.symbol($symbol).ok().map(|address| {
                        unsafe { std::mem::transmute(address.as_ptr()) }
                    }),)*
                    _owner: owner,
                })
            }
        }
    };
}

symbols! {
    Gbm {
        create: fn(c_int) -> Handle = c"gbm_create_device";
        destroy: fn(Handle) = c"gbm_device_destroy";
        buffer: fn(Handle, u32, u32, u32, u32) -> Handle = c"gbm_bo_create";
        destroy_buffer: fn(Handle) = c"gbm_bo_destroy";
        buffer_fd: fn(Handle) -> c_int = c"gbm_bo_get_fd";
        stride: fn(Handle) -> u32 = c"gbm_bo_get_stride";
    } optional {
        backend: fn(Handle) -> *const c_char = c"gbm_device_get_backend_name";
        modifier: fn(Handle) -> u64 = c"gbm_bo_get_modifier";
    }
}

symbols! {
    Egl {
        display: fn(u32, Handle, *const EglAttr) -> Handle = c"eglGetPlatformDisplay";
        initialize: fn(Handle, *mut EglInt, *mut EglInt) -> EglBool = c"eglInitialize";
        terminate: fn(Handle) -> EglBool = c"eglTerminate";
        query: fn(Handle, EglInt) -> *const c_char = c"eglQueryString";
        bind_api: fn(u32) -> EglBool = c"eglBindAPI";
        choose: fn(Handle, *const EglInt, *mut Handle, EglInt, *mut EglInt) -> EglBool = c"eglChooseConfig";
        surface: fn(Handle, Handle, *const EglInt) -> Handle = c"eglCreatePbufferSurface";
        context: fn(Handle, Handle, Handle, *const EglInt) -> Handle = c"eglCreateContext";
        make_current: fn(Handle, Handle, Handle, Handle) -> EglBool = c"eglMakeCurrent";
        destroy_context: fn(Handle, Handle) -> EglBool = c"eglDestroyContext";
        destroy_surface: fn(Handle, Handle) -> EglBool = c"eglDestroySurface";
    } optional {
        get_proc: fn(*const c_char) -> Handle = c"eglGetProcAddress";
        create_sync: fn(Handle, u32, *const EglAttr) -> Handle = c"eglCreateSync";
        destroy_sync: fn(Handle, Handle) -> EglBool = c"eglDestroySync";
    }
}

symbols! {
    Gles {
        clear_color: fn(f32, f32, f32, f32) = c"glClearColor";
        clear: fn(u32) = c"glClear";
        finish: fn() = c"glFinish";
        read: fn(c_int, c_int, c_int, c_int, u32, u32, *mut c_void) = c"glReadPixels";
        string: fn(u32) -> *const c_char = c"glGetString";
        error: fn() -> u32 = c"glGetError";
    } optional {}
}

struct Api {
    gl: Gles,
    egl: Egl,
}

impl Api {
    fn load() -> Result<Self, String> {
        let egl = Library::open_path(c"libEGL.so.1", false)
            .map_err(|err| format!("dlopen libEGL.so.1 failed: {err}"))?;
        let egl = Egl::load(egl)?;
        let gl = Library::open_path(c"libGLESv2.so.2", false)
            .map_err(|err| format!("dlopen libGLESv2.so.2 failed: {err}"))?;
        Ok(Self {
            gl: Gles::load(gl)?,
            egl,
        })
    }
}

unsafe fn text(value: *const c_char, fallback: &str) -> String {
    if value.is_null() {
        fallback.to_owned()
    } else {
        unsafe { CStr::from_ptr(value) }
            .to_string_lossy()
            .into_owned()
    }
}

struct Device<'a> {
    api: &'a Gbm,
    device: Handle,
    buffer: Handle,
    fd: Option<OwnedFd>,
    short_row: bool,
}

impl<'a> Device<'a> {
    fn open(api: &'a Gbm, fd: c_int, path: &Path) -> Result<Self, u8> {
        let device = unsafe { (api.create)(fd) };
        if device.is_null() {
            eprintln!("gbm_create_device({}) failed", path.display());
            return Err(3);
        }
        let backend = api.backend.map_or_else(
            || "unknown".into(),
            |query| unsafe { text(query(device), "null") },
        );
        println!("gbm_backend={backend}");

        let buffer = unsafe {
            (api.buffer)(
                device,
                WIDTH,
                256,
                GBM_FORMAT_XRGB8888,
                GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING,
            )
        };
        let mut short_row = false;
        let fd = if buffer.is_null() {
            println!("gbm_bo_ok=0");
            None
        } else {
            let stride = unsafe { (api.stride)(buffer) };
            let modifier = api
                .modifier
                .map_or(DRM_FORMAT_MOD_INVALID, |modifier| unsafe {
                    modifier(buffer)
                });
            short_row = modifier == DRM_FORMAT_MOD_LINEAR && stride < WIDTH * 4;
            if short_row {
                eprintln!(
                    "GBM linear XRGB8888 stride {stride} is smaller than {} bytes",
                    WIDTH * 4
                );
            }
            let fd = unsafe { (api.buffer_fd)(buffer) };
            println!("gbm_bo_ok=1 stride={stride} modifier=0x{modifier:x} dmabuf_fd={fd}");
            (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
        };
        Ok(Self {
            api,
            device,
            buffer,
            fd,
            short_row,
        })
    }
}

impl Drop for Device<'_> {
    fn drop(&mut self) {
        drop(self.fd.take());
        unsafe {
            if !self.buffer.is_null() {
                (self.api.destroy_buffer)(self.buffer);
            }
            (self.api.destroy)(self.device);
        }
    }
}

fn native_fence(api: &Api, display: Handle) -> bool {
    let (Some(create), Some(destroy), Some(get_proc)) =
        (api.egl.create_sync, api.egl.destroy_sync, api.egl.get_proc)
    else {
        return true;
    };
    let dup = unsafe { get_proc(c"eglDupNativeFenceFDANDROID".as_ptr()) };
    if dup.is_null() {
        return true;
    }
    let dup: unsafe extern "C" fn(Handle, Handle) -> c_int = unsafe { std::mem::transmute(dup) };
    let sync = unsafe { create(display, EGL_SYNC_NATIVE_FENCE_ANDROID, ptr::null()) };
    if sync.is_null() {
        return true;
    }
    unsafe {
        (api.gl.finish)();
        let fd = dup(display, sync);
        println!("egl_native_fence_fd={fd}");
        if fd >= 0 {
            drop(OwnedFd::from_raw_fd(fd));
        }
        if destroy(display, sync) == 0 {
            eprintln!("eglDestroySync failed");
            return false;
        }
        true
    }
}

/// Own a display after initialization, including partially built contexts.
struct Session<'a> {
    egl: &'a Egl,
    display: Handle,
    surface: Handle,
    context: Handle,
    current: bool,
    released: &'a mut bool,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let check = |status: EglBool, op: &str| {
            if status == 0 {
                eprintln!("{op} failed");
            }
            status != 0
        };
        // SAFETY: each non-null handle belongs to this initialized display.
        // Evaluate every cleanup call, even after a previous one failed.
        unsafe {
            if self.current {
                *self.released &= check(
                    (self.egl.make_current)(
                        self.display,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                    ),
                    "eglMakeCurrent (unbind)",
                );
            }
            if !self.context.is_null() {
                *self.released &= check(
                    (self.egl.destroy_context)(self.display, self.context),
                    "eglDestroyContext",
                );
            }
            if !self.surface.is_null() {
                *self.released &= check(
                    (self.egl.destroy_surface)(self.display, self.surface),
                    "eglDestroySurface",
                );
            }
            *self.released &= check((self.egl.terminate)(self.display), "eglTerminate");
        }
    }
}

fn draw(
    api: &Api,
    display: Handle,
    expected: Option<&str>,
    renderer: &mut String,
) -> Result<(), u8> {
    let (mut major, mut minor) = (0, 0);
    if display.is_null() || unsafe { (api.egl.initialize)(display, &mut major, &mut minor) } == 0 {
        return Err(4);
    }
    let mut released = true;
    let mut session = Session {
        released: &mut released,
        egl: &api.egl,
        display,
        surface: ptr::null_mut(),
        context: ptr::null_mut(),
        current: false,
    };
    let vendor = unsafe { text((api.egl.query)(display, EGL_VENDOR), "(null)") };
    println!("egl_version={major}.{minor} egl_vendor={vendor}");
    let (mut config, mut count) = (ptr::null_mut(), 0);
    // SAFETY: the initialized display outlives all objects and the attribute lists end in EGL_NONE.
    unsafe {
        if (api.egl.bind_api)(EGL_OPENGL_ES_API) == 0 {
            eprintln!("eglBindAPI failed");
            return Err(4);
        }
        if (api.egl.choose)(
            display,
            CONFIG_ATTRIBUTES.as_ptr(),
            &mut config,
            1,
            &mut count,
        ) == 0
            || count < 1
        {
            return Err(5);
        }
        session.surface = (api.egl.surface)(display, config, PBUFFER_ATTRIBUTES.as_ptr());
        session.context = (api.egl.context)(
            display,
            config,
            ptr::null_mut(),
            CONTEXT_ATTRIBUTES.as_ptr(),
        );
        if session.surface.is_null()
            || session.context.is_null()
            || (api.egl.make_current)(display, session.surface, session.surface, session.context)
                == 0
        {
            return Err(6);
        }
        session.current = true;
    }

    let version = unsafe { text((api.gl.string)(GL_VERSION), "(null)") };
    *renderer = unsafe { text((api.gl.string)(GL_RENDERER), "") };
    println!("gl_renderer={renderer}\ngl_version={version}");
    // SAFETY: the session has a current GLES context on a 64 x 64 pbuffer.
    unsafe {
        (api.gl.clear_color)(0.25, 0.50, 0.75, 1.0);
        (api.gl.clear)(GL_COLOR_BUFFER_BIT);
    }
    let fence_ok = native_fence(api, display);
    let mut pixels = [[0u8; 4]; 64 * 64];
    // SAFETY: one four-byte RGBA texel per pixel, including the final row.
    unsafe {
        (api.gl.finish)();
        (api.gl.read)(
            0,
            0,
            64,
            64,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            pixels.as_mut_ptr().cast(),
        );
    }
    let gl_error = unsafe { (api.gl.error)() };
    if gl_error != 0 {
        eprintln!("glGetError after readback: {gl_error:#x}");
    }
    let matched = pixels
        .iter()
        .filter(|[r, g, b, a]| {
            (60..=68).contains(r) && (124..=132).contains(g) && (188..=196).contains(b) && *a >= 250
        })
        .count();
    let [r, g, b, a] = pixels[32 * 64 + 32];
    println!("gl_pixel={r},{g},{b},{a} gl_pixels_matched={matched}/4096");
    if expected.is_some_and(|name| !renderer.contains(name)) {
        return Err(8);
    }
    drop(session);
    if !released || !fence_ok || gl_error != 0 || matched != pixels.len() {
        return Err(7);
    }
    Ok(())
}

fn probe_gbm(
    api: &Api,
    path: &Path,
    expected: Option<&str>,
    renderer: &mut String,
) -> Result<(), u8> {
    let gbm = Library::open_path(c"libgbm.so.1", false)
        .and_then(Gbm::load)
        .map_err(|err| {
            eprintln!("{err}");
            1u8
        })?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            let code = error.raw_os_error().unwrap_or(0);
            eprintln!("open drm: {}", unsafe { text(strerror(code), "(null)") });
            2u8
        })?;
    let device = Device::open(&gbm, file.as_raw_fd(), path)?;
    // SAFETY: the GBM device lives until after the EGL display is terminated.
    let display = unsafe { (api.egl.display)(EGL_PLATFORM_GBM_KHR, device.device, ptr::null()) };
    draw(api, display, expected, renderer)?;
    if device.short_row {
        return Err(10);
    }
    if device.fd.is_none() {
        eprintln!("GBM buffer or dma-buf export failed");
        return Err(10);
    }
    Ok(())
}

fn probe_devices(api: &Api, expected: Option<&str>, renderer: &mut String) -> Result<(), u8> {
    let get_proc = api.egl.get_proc.ok_or(1u8)?;
    let symbol = unsafe { get_proc(c"eglQueryDevicesEXT".as_ptr()) };
    if symbol.is_null() {
        return Err(1);
    }
    // SAFETY: EGL_EXT_device_enumeration defines this signature.
    let query: unsafe extern "C" fn(EglInt, *mut Handle, *mut EglInt) -> EglBool =
        unsafe { std::mem::transmute(symbol) };
    let mut devices = [ptr::null_mut(); 256];
    let mut count = 0;
    // SAFETY: pass the array's actual capacity and check both returned counts.
    unsafe {
        if query(0, ptr::null_mut(), &mut count) == 0
            || !(1..=256).contains(&count)
            || query(devices.len() as i32, devices.as_mut_ptr(), &mut count) == 0
            || !(1..=256).contains(&count)
        {
            return Err(1);
        }
    }
    let mut failure = None;
    for &device in &devices[..count as usize] {
        // SAFETY: device is from the same EGL implementation as display.
        let display = unsafe { (api.egl.display)(EGL_PLATFORM_DEVICE_EXT, device, ptr::null()) };
        let mut current = String::new();
        match draw(api, display, expected, &mut current) {
            // A render or cleanup failure on the expected device is final. A renderer
            // mismatch returns 8 before the pixel check, so search can continue.
            result @ (Ok(()) | Err(7)) => {
                *renderer = current;
                return result;
            }
            Err(code) => {
                if renderer.is_empty() {
                    *renderer = current;
                }
                if matches!(failure, None | Some(8)) {
                    failure = Some(code);
                }
            }
        }
    }
    Err(failure.unwrap_or(1))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Gles,
    Vulkan,
    Both,
}

struct Plan {
    mode: Mode,
    node: String,
    device: bool,
    expected: Option<String>,
    dry_run: bool,
}

impl Plan {
    fn parse() -> Result<Self, &'static str> {
        let mut args = env::args().skip(1);
        let (mut mode, mut node, mut expected) = (None, None, None);
        let (mut device, mut dry_run) = (false, false);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--only-vk" | "--only-gles" | "--with-vk" => {
                    if mode.is_some() {
                        return Err("specify one probe mode");
                    }
                    mode = Some(match arg.as_str() {
                        "--only-vk" => Mode::Vulkan,
                        "--with-vk" => Mode::Both,
                        _ => Mode::Gles,
                    });
                }
                "--egl-device" => device = true,
                "--dry-run" => dry_run = true,
                value
                    if value == "--expect-renderer" || value.starts_with("--expect-renderer=") =>
                {
                    if expected.is_some() {
                        return Err("duplicate --expect-renderer");
                    }
                    let value = value
                        .strip_prefix("--expect-renderer=")
                        .map(str::to_owned)
                        .or_else(|| args.next().filter(|v| !v.starts_with('-')));
                    expected = Some(
                        value
                            .filter(|v| !v.is_empty())
                            .ok_or("missing renderer substring")?,
                    );
                }
                value if value.starts_with('-') => return Err("unknown option"),
                _ if node.is_some() => return Err("unexpected second render node"),
                _ => node = Some(arg),
            }
        }
        let mode = mode.unwrap_or(Mode::Gles);
        if device && mode == Mode::Vulkan {
            return Err("--egl-device requires GLES");
        }
        if node.is_some() && (device || mode != Mode::Gles) {
            return Err("a render node requires GBM GLES only");
        }
        let node = node.unwrap_or_else(|| {
            if device || mode == Mode::Vulkan {
                "-"
            } else {
                "/dev/dri/renderD128"
            }
            .into()
        });
        Ok(Self {
            mode,
            node,
            device,
            expected,
            dry_run,
        })
    }
}

fn main() -> ExitCode {
    let plan = match Plan::parse() {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("{error}");
            return 2.into();
        }
    };
    let gles = plan.mode != Mode::Vulkan;
    let vk = plan.mode != Mode::Gles;
    if plan.dry_run {
        println!(
            "plan: gles={} vk={} egl_device={} node={}",
            u8::from(gles),
            u8::from(vk),
            u8::from(plan.device),
            plan.node
        );
        return ExitCode::SUCCESS;
    }
    let expected = plan.expected.as_deref();
    if gles {
        let mut renderer = String::new();
        let result = Api::load()
            .map_err(|err| {
                eprintln!("{err}");
                1u8
            })
            .and_then(|api| {
                if plan.device {
                    probe_devices(&api, expected, &mut renderer)
                } else {
                    probe_gbm(&api, Path::new(&plan.node), expected, &mut renderer)
                }
            });
        let status = if result.is_ok() { "PASS" } else { "FAIL" };
        let renderer = if renderer.is_empty() {
            "none"
        } else {
            &renderer
        };
        println!("gles_result={status} renderer={renderer}");
        if let Err(code) = result {
            if vk {
                println!("vk_result=SKIP reason=gles_failed");
            }
            return code.into();
        }
    }
    if vk {
        match vulkan_smoke::run_with_node(None, expected) {
            Ok(name) => println!("vk_result=PASS device={name}"),
            Err(error) => {
                eprintln!("{error}");
                println!("vk_result=FAIL device=none");
                return 9.into();
            }
        }
    }
    ExitCode::SUCCESS
}
