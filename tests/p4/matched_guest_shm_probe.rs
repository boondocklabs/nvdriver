//! Linux guest preflight. The child must reopen the named POSIX object after exec.
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::process::{self, Command};

const LEN: usize = 4096;
const O_RDWR: i32 = 2;
#[cfg(target_os = "macos")]
const O_CREAT_EXCL: i32 = 0x0200 | 0x0800;
#[cfg(not(target_os = "macos"))]
const O_CREAT_EXCL: i32 = 0o100 | 0o200;

// These are the host libc interfaces exercised by the test executable.
unsafe extern "C" {
    #[cfg(target_os = "macos")]
    fn shm_open(name: *const c_char, flags: i32, ...) -> i32;
    #[cfg(not(target_os = "macos"))]
    fn shm_open(name: *const c_char, flags: i32, mode: u32) -> i32;
    fn shm_unlink(name: *const c_char) -> i32;
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64)
        -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

struct Object<'a> {
    file: File,
    unlink: Option<&'a CStr>,
}

impl<'a> Object<'a> {
    fn open(name: &'a CStr, create: bool) -> io::Result<Self> {
        let flags = O_RDWR | if create { O_CREAT_EXCL } else { 0 };
        // SAFETY: name is NUL terminated. Only the exclusive creator owns unlink.
        let fd = unsafe { shm_open(name.as_ptr(), flags, 0o600) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: shm_open returned a new descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        let obj = Self {
            file,
            unlink: create.then_some(name),
        };
        if create {
            obj.file.set_len(LEN as u64)?;
        }
        Ok(obj)
    }

    fn map(&self) -> io::Result<Mapping> {
        // Darwin reports the rounded VM page size for a shared-memory
        // object. Both processes only access the first LEN bytes.
        if self.file.metadata()?.len() < LEN as u64 {
            return Err(io::Error::other("unexpected shared object length"));
        }
        // SAFETY: live 4 KiB object, PROT_READ | PROT_WRITE and MAP_SHARED.
        let p = unsafe { mmap(std::ptr::null_mut(), LEN, 3, 1, self.file.as_raw_fd(), 0) };
        if p.addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapping(p.cast()))
    }
}

impl Drop for Object<'_> {
    fn drop(&mut self) {
        if let Some(name) = self.unlink {
            // SAFETY: name lives through Drop.
            unsafe {
                shm_unlink(name.as_ptr());
            }
        }
    }
}

struct Mapping(*mut u8);
impl Mapping {
    fn read(&self) -> u8 {
        // SAFETY: the parent waits for the child before reading this byte.
        unsafe { self.0.read_volatile() }
    }
    fn write(&self, value: u8) {
        // SAFETY: the two processes have disjoint write phases.
        unsafe {
            self.0.write_volatile(value);
        }
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the only owner of this mapping.
        unsafe {
            munmap(self.0.cast(), LEN);
        }
    }
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if let Some(arg) = args.next() {
        if args.next().is_some() {
            process::exit(2);
        }
        let name = CString::new(arg.as_encoded_bytes())?;
        let map = Object::open(&name, false)?.map()?;
        if map.read() != b'P' {
            return Err(io::Error::other("missing parent byte"));
        }
        map.write(b'4');
        return Ok(());
    }
    let key = format!("/p4-preflight-{}", process::id());
    let name = CString::new(key.as_bytes())?;
    let object = Object::open(&name, true)?;
    let map = object.map()?;
    map.write(b'P');
    #[cfg(target_os = "linux")]
    let executable = "/proc/self/exe";
    #[cfg(not(target_os = "linux"))]
    let executable = std::env::current_exe()?;
    if !Command::new(executable).arg(key).status()?.success() || map.read() != b'4' {
        return Err(io::Error::other("child did not update shared memory"));
    }
    println!("P4_POSIX_SHM_REEXEC_PASS");
    Ok(())
}
