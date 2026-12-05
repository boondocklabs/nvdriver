// SPDX-License-Identifier: MIT
//! Standalone offscreen GBM, EGL and GLES2 probe for desktop driver parity.
//! Build: rustc --edition=2024 -O tools/ioctl_capture/desktop_gl_vk_probe.rs -o target/desktop-gl-vk-probe

#[path = "../probe_library.rs"]
mod probe_library;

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

const GBM_FORMAT_XRGB8888: u32 = 0x34325258;
const GBM_BO_USE_SCANOUT: u32 = 1;
const GBM_BO_USE_RENDERING: u32 = 1 << 2;
const EGL_NONE: EglInt = 0x3038;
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

macro_rules! symbols {
    (
        $name:ident {
            $($field:ident: fn($($param:ty),*) $(-> $ret:ty)? = $required:literal;)*
        } optional {
            $($opt:ident: fn($($opt_param:ty),*) $(-> $opt_ret:ty)? = $symbol:literal;)*
        }
    ) => {
        struct $name {
            $($field: unsafe extern "C" fn($($param),*) $(-> $ret)?,)*
            $($opt: Option<unsafe extern "C" fn($($opt_param),*) $(-> $opt_ret)?>,)*
        }
        impl $name {
            fn load(library: &Library) -> Result<Self, String> {
                Ok(Self {
                    $($field: {
                        let address = library.symbol($required)?;
                        // The driver API fixes the signature paired with this symbol.
                        unsafe { std::mem::transmute(address.as_ptr()) }
                    },)*
                    $($opt: library.symbol($symbol).ok().map(|address| {
                        unsafe { std::mem::transmute(address.as_ptr()) }
                    }),)*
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
    } optional {}
}

struct Api {
    gbm: Gbm,
    egl: Egl,
    gl: Gles,
}

impl Api {
    fn load() -> Result<Self, String> {
        let gbm = Library::open_path(c"libgbm.so.1", false)
            .map_err(|err| format!("dlopen libgbm.so.1 failed: {err}"))?;
        let egl = Library::open_path(c"libEGL.so.1", false)
            .map_err(|err| format!("dlopen libEGL.so.1 failed: {err}"))?;
        let gl = Library::open_path(c"libGLESv2.so.2", false)
            .map_err(|err| format!("dlopen libGLESv2.so.2 failed: {err}"))?;
        Ok(Self {
            gbm: Gbm::load(&gbm)?,
            egl: Egl::load(&egl)?,
            gl: Gles::load(&gl)?,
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
                256,
                256,
                GBM_FORMAT_XRGB8888,
                GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING,
            )
        };
        let fd = if buffer.is_null() {
            println!("gbm_bo_ok=0");
            None
        } else {
            let stride = unsafe { (api.stride)(buffer) };
            let modifier = api
                .modifier
                .map_or(0, |modifier| unsafe { modifier(buffer) });
            let fd = unsafe { (api.buffer_fd)(buffer) };
            println!("gbm_bo_ok=1 stride={stride} modifier=0x{modifier:x} dmabuf_fd={fd}");
            (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
        };
        Ok(Self {
            api,
            device,
            buffer,
            fd,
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

fn native_fence(api: &Api, display: Handle) {
    let (Some(create), Some(destroy), Some(get_proc)) =
        (api.egl.create_sync, api.egl.destroy_sync, api.egl.get_proc)
    else {
        return;
    };
    let dup = unsafe { get_proc(c"eglDupNativeFenceFDANDROID".as_ptr()) };
    if dup.is_null() {
        return;
    }
    let dup: unsafe extern "C" fn(Handle, Handle) -> c_int = unsafe { std::mem::transmute(dup) };
    let sync = unsafe { create(display, EGL_SYNC_NATIVE_FENCE_ANDROID, ptr::null()) };
    if sync.is_null() {
        return;
    }
    unsafe {
        (api.gl.finish)();
        let fd = dup(display, sync);
        println!("egl_native_fence_fd={fd}");
        if fd >= 0 {
            drop(OwnedFd::from_raw_fd(fd));
        }
        destroy(display, sync);
    }
}

fn run(api: &Api, path: &Path) -> Result<bool, u8> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            let code = error.raw_os_error().unwrap_or(0);
            eprintln!("open drm: {}", unsafe { text(strerror(code), "(null)") });
            2u8
        })?;
    let device = Device::open(&api.gbm, file.as_raw_fd(), path)?;
    let display = unsafe { (api.egl.display)(EGL_PLATFORM_GBM_KHR, device.device, ptr::null()) };
    let (mut major, mut minor) = (0, 0);
    if display.is_null() || unsafe { (api.egl.initialize)(display, &mut major, &mut minor) } == 0 {
        eprintln!("eglInitialize failed");
        return Err(4);
    }
    let vendor = unsafe { text((api.egl.query)(display, EGL_VENDOR), "(null)") };
    println!("egl_version={major}.{minor} egl_vendor={vendor}");
    unsafe { (api.egl.bind_api)(EGL_OPENGL_ES_API) };

    let (mut config, mut count) = (ptr::null_mut(), 0);
    if unsafe {
        (api.egl.choose)(
            display,
            CONFIG_ATTRIBUTES.as_ptr(),
            &mut config,
            1,
            &mut count,
        )
    } == 0
        || count < 1
    {
        eprintln!("eglChooseConfig failed");
        // Match the probe's process-exit cleanup after an initialized display fails.
        std::mem::forget(device);
        return Err(5);
    }
    let surface = unsafe { (api.egl.surface)(display, config, PBUFFER_ATTRIBUTES.as_ptr()) };
    let context = unsafe {
        (api.egl.context)(
            display,
            config,
            ptr::null_mut(),
            CONTEXT_ATTRIBUTES.as_ptr(),
        )
    };
    if surface.is_null()
        || context.is_null()
        || unsafe { (api.egl.make_current)(display, surface, surface, context) } == 0
    {
        eprintln!("eglMakeCurrent failed");
        std::mem::forget(device);
        return Err(6);
    }

    let version = unsafe { text((api.gl.string)(GL_VERSION), "(null)") };
    let renderer = unsafe { text((api.gl.string)(GL_RENDERER), "(null)") };
    println!("gl_renderer={renderer}\ngl_version={version}");
    unsafe {
        (api.gl.clear_color)(0.25, 0.50, 0.75, 1.0);
        (api.gl.clear)(GL_COLOR_BUFFER_BIT);
    }
    native_fence(api, display);

    let mut pixel = [0u8; 4];
    unsafe {
        (api.gl.finish)();
        (api.gl.read)(
            32,
            32,
            1,
            1,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            pixel.as_mut_ptr().cast(),
        );
    }
    let [r, g, b, a] = pixel;
    println!("gl_pixel={r},{g},{b},{a}");
    unsafe {
        (api.egl.make_current)(display, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        (api.egl.destroy_context)(display, context);
        (api.egl.destroy_surface)(display, surface);
        (api.egl.terminate)(display);
    }
    drop(device);
    Ok((60..=68).contains(&r) && (124..=132).contains(&g) && (188..=196).contains(&b))
}

fn main() -> ExitCode {
    let drm_path = env::args_os()
        .nth(1)
        .unwrap_or_else(|| "/dev/dri/renderD128".into());
    let api = match Api::load() {
        Ok(api) => api,
        Err(error) => {
            eprintln!("{error}");
            return 1.into();
        }
    };
    match run(&api, Path::new(&drm_path)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => 7.into(),
        Err(code) => code.into(),
    }
}
