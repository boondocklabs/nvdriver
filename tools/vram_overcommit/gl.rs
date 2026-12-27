// SPDX-License-Identifier: MIT
use super::{probe_library::Library, Allocation, Backend, Options, Staging, Transfer};
use std::{
    ffi::{c_char, c_void, CStr},
    ptr::{null, null_mut},
};

type Handle = *mut c_void;
const EGL_PLATFORM_DEVICE_EXT: u32 = 0x313f;
const EGL_OPENGL_API: u32 = 0x30a2;
const EGL_EXTENSIONS: i32 = 0x3055;
const GL_NUM_DEVICE_UUIDS_EXT: u32 = 0x9596;
const GL_DEVICE_UUID_EXT: u32 = 0x9597;
const GL_OUT_OF_MEMORY: u32 = 0x0505;
const GL_TOTAL_MEMORY_NVX: u32 = 0x9048;
const GL_EVICTION_COUNT_NVX: u32 = 0x904a;
const GL_EVICTED_MEMORY_NVX: u32 = 0x904b;

api! {
    Egl {
        proc: fn(*const c_char) -> Handle = c"eglGetProcAddress";
        display: fn(u32, Handle, *const isize) -> Handle = c"eglGetPlatformDisplay";
        init: fn(Handle, *mut i32, *mut i32) -> u32 = c"eglInitialize";
        bind: fn(u32) -> u32 = c"eglBindAPI";
        context: fn(Handle, Handle, Handle, *const i32) -> Handle = c"eglCreateContext";
        current: fn(Handle, Handle, Handle, Handle) -> u32 = c"eglMakeCurrent";
        error: fn() -> u32 = c"eglGetError";
    }
}
api! {
    Gl {
        error: fn() -> u32 = c"glGetError";
        info: fn(u32, *mut i32) = c"glGetIntegerv";
        create: fn(i32, *mut u32) = c"glCreateBuffers";
        delete: fn(i32, *const u32) = c"glDeleteBuffers";
        storage: fn(u32, isize, *const c_void, u32) = c"glNamedBufferStorage";
        map: fn(u32, isize, isize, u32) -> Handle = c"glMapNamedBufferRange";
        clear: fn(u32, u32, u32, u32, *const c_void) = c"glClearNamedBufferData";
        copy: fn(u32, u32, isize, isize, isize) = c"glCopyNamedBufferSubData";
        finish: fn() = c"glFinish";
    }
}

impl Egl {
    fn extension(&self, name: &CStr) -> Result<Handle, String> {
        // SAFETY: the name is a live, terminated extension symbol.
        let ptr = unsafe { (self.proc)(name.as_ptr()) };
        if ptr.is_null() {
            Err(format!("missing {}", name.to_string_lossy()))
        } else {
            Ok(ptr)
        }
    }

    fn activate(&self) -> Result<(), String> {
        type Query = unsafe extern "C" fn(i32, *mut Handle, *mut i32) -> u32;
        type Extensions = unsafe extern "C" fn(Handle, i32) -> *const c_char;
        let (mut devices, mut n) = ([null_mut(); 16], 0);
        let mut dpy = null_mut();
        // SAFETY: extension signatures follow EGL_EXT_device_query and
        // EGL_EXT_device_enumeration. All handles belong to the loaded EGL.
        unsafe {
            let query: Query = std::mem::transmute(self.extension(c"eglQueryDevicesEXT")?);
            let extensions: Extensions =
                std::mem::transmute(self.extension(c"eglQueryDeviceStringEXT")?);
            if query(devices.len() as i32, devices.as_mut_ptr(), &mut n) == 0 {
                return Err("EGL cannot list devices".into());
            }
            for &device in &devices[..n as usize] {
                let ext = extensions(device, EGL_EXTENSIONS);
                if !ext.is_null()
                    && CStr::from_ptr(ext)
                        .to_bytes()
                        .split(|&c| c == b' ')
                        .any(|s| s == b"EGL_NV_device_cuda")
                {
                    dpy = (self.display)(EGL_PLATFORM_DEVICE_EXT, device, null());
                    if !dpy.is_null() {
                        break;
                    }
                }
            }
            if dpy.is_null()
                || (self.init)(dpy, null_mut(), null_mut()) == 0
                || (self.bind)(EGL_OPENGL_API) == 0
            {
                return Err(format!("no NVIDIA EGL device: {:#x}", (self.error)()));
            }
            let attrs = [0x3098, 4, 0x30fb, 5, 0x3038]; // OpenGL 4.5, EGL_NONE
            let ctx = (self.context)(dpy, null_mut(), null_mut(), attrs.as_ptr());
            if ctx.is_null() || (self.current)(dpy, null_mut(), null_mut(), ctx) == 0 {
                return Err(format!("no OpenGL 4.5 context: {:#x}", (self.error)()));
            }
        }
        Ok(())
    }
}

impl Gl {
    fn check(&self, what: &str) -> Result<(), String> {
        // SAFETY: the current thread owns the OpenGL context.
        let err = unsafe { (self.error)() };
        if err == 0 {
            Ok(())
        } else {
            Err(format!("{what}: OpenGL error {err:#x}"))
        }
    }
    fn value(&self, name: u32) -> Result<i32, String> {
        let mut value = 0;
        // SAFETY: each queried property has one signed integer output.
        unsafe { (self.info)(name, &mut value) };
        self.check("glGetIntegerv")?;
        Ok(value)
    }
}

pub(super) struct OpenGl {
    gl: Gl,
    staging: u32,
    host: Staging,
}

impl Backend for OpenGl {
    type Handle = u32;
    fn open(opts: &Options) -> Result<(Self, String, u64), String> {
        let egl = Egl::load(&Library::open_path(c"libEGL.so.1", false)?)?;
        egl.activate()?;
        let gl = Gl::load(&Library::open_path(c"libOpenGL.so.0", false)?)?;
        if gl.value(GL_NUM_DEVICE_UUIDS_EXT)? != 1 {
            return Err("cannot identify a single OpenGL GPU".into());
        }
        let (mut uuid, mut staging) = ([0; 16], 0);
        const MAP: u32 = 1 | 2 | 0x40 | 0x80; // read, write, persistent, coherent
        const CLIENT_STORAGE: u32 = 0x200;
        // SAFETY: GL_EXT_memory_object defines the 16-byte UUID and query
        // signature. The mapping covers the complete immutable buffer.
        unsafe {
            let query: unsafe extern "C" fn(u32, u32, *mut u8) =
                std::mem::transmute(egl.extension(c"glGetUnsignedBytei_vEXT")?);
            query(GL_DEVICE_UUID_EXT, 0, uuid.as_mut_ptr());
            gl.check("GL_DEVICE_UUID_EXT")?;
            let uuid = opts.identify(uuid)?;
            let total = u64::try_from(gl.value(GL_TOTAL_MEMORY_NVX)?)
                .map_err(|_| "invalid GL memory size")?
                * 1024;
            (gl.create)(1, &mut staging);
            (gl.storage)(staging, opts.chunk as isize, null(), MAP | CLIENT_STORAGE);
            let ptr = (gl.map)(staging, 0, opts.chunk as isize, MAP);
            gl.check("staging buffer")?;
            let host = Staging::new(ptr, opts.chunk)?;
            Ok((Self { gl, staging, host }, uuid, total))
        }
    }
    fn staging(&mut self) -> &mut [u8] {
        self.host.bytes()
    }
    fn alloc(&mut self, bytes: usize) -> Result<Allocation<u32>, String> {
        let mut name = 0;
        // SAFETY: use the new buffer in the current context. A clear forces
        // placement of lazy allocations before checking for refusal.
        unsafe {
            (self.gl.create)(1, &mut name);
            (self.gl.storage)(name, bytes as isize, null(), 0);
            (self.gl.clear)(name, 0x8236, 0x8d94, 0x1405, null()); // R32UI, RED_INTEGER, UNSIGNED_INT
            (self.gl.finish)();
            match (self.gl.error)() {
                0 => Ok(Allocation::Buffer(name)),
                GL_OUT_OF_MEMORY => {
                    (self.gl.delete)(1, &name);
                    Ok(Allocation::Refused(GL_OUT_OF_MEMORY as i32))
                }
                e => Err(format!("glNamedBufferStorage: OpenGL error {e:#x}")),
            }
        }
    }
    fn copy(&mut self, op: Transfer<u32>, bytes: usize) -> Result<(), String> {
        let (src, dst) = op.endpoints(self.staging);
        // SAFETY: the buffers are live, disjoint and at least bytes long.
        unsafe {
            (self.gl.copy)(src, dst, 0, 0, bytes as isize);
            (self.gl.finish)();
        }
        self.gl.check("glCopyNamedBufferSubData")
    }
    fn evictions(&self) -> Result<Option<(i32, i32)>, String> {
        Ok(Some((
            self.gl.value(GL_EVICTION_COUNT_NVX)?,
            self.gl.value(GL_EVICTED_MEMORY_NVX)? / 1024,
        )))
    }
}
