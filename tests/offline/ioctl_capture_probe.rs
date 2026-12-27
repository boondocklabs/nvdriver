// SPDX-License-Identifier: MIT
// Compiled into the shim by test_ioctl_capture.py. Use a fake fd, a fake
// ioctl and isolated temporary files. No NVIDIA device is accessed.
use std::{
    os::unix::fs::symlink,
    sync::atomic::{AtomicI32, AtomicU8, Ordering::SeqCst},
    thread,
};

const F_GETFD: c_int = 1;
const F_SETPIPE_SZ: c_int = 1031;
const LOCK_UN: c_int = 8;
const EPERM: c_int = 1;
const ENOLCK: c_int = 37;

#[derive(Clone, Copy)]
#[repr(C)]
struct Limits {
    current: u64,
    maximum: u64,
}

unsafe extern "C" {
    fn fork() -> c_int;
    fn _exit(status: c_int) -> !;
    fn waitpid(pid: c_int, status: *mut c_int, flags: c_int) -> c_int;
    fn dup2(old: c_int, new: c_int) -> c_int;
    fn alarm(seconds: u32) -> u32;
    fn signal(signum: c_int, handler: usize) -> usize;
    fn getrlimit(resource: c_int, limits: *mut Limits) -> c_int;
    fn setrlimit(resource: c_int, limits: *const Limits) -> c_int;
    fn prctl(op: c_int, ...) -> c_int;
    fn pthread_create(
        thread: *mut usize,
        attr: *const c_void,
        entry: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
    ) -> c_int;
    fn pthread_cancel(thread: usize) -> c_int;
    fn pthread_join(thread: usize, result: *mut *mut c_void) -> c_int;
}

unsafe extern "C-unwind" {
    fn pthread_testcancel();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn readlink(path: *const i8, buf: *mut u8, size: usize) -> isize {
    if unsafe { std::ffi::CStr::from_ptr(path) }.to_bytes() != b"/proc/self/fd/555" {
        return -1;
    }
    let name = b"/dev/nvidiactl";
    let n = name.len().min(size);
    unsafe { ptr::copy_nonoverlapping(name.as_ptr(), buf, n) };
    n as isize
}

unsafe extern "C" fn fake(_: c_int, _: c_ulong, _: ...) -> c_int {
    unsafe { __errno_location().write(EPERM) };
    -1
}

fn capture(data: &mut [u8]) {
    let mut top = [0_u64, 0, data.as_mut_ptr() as u64, data.len() as u64];
    let rc = unsafe { ioctl(555, 0xc020462a, top.as_mut_ptr().cast::<c_void>()) };
    assert_eq!((rc, unsafe { *__errno_location() }), (-1, EPERM));
}

fn submit() {
    capture(&mut []);
}

fn child(test: impl FnOnce()) -> c_int {
    let pid = unsafe { fork() };
    assert!(pid >= 0);
    if pid == 0 {
        test();
        unsafe { _exit(0) }
    }
    let mut status = 0;
    assert_eq!(unsafe { waitpid(pid, &mut status, 0) }, pid);
    assert_eq!(status, 0);
    pid
}

fn path() -> PathBuf {
    output().config.as_ref().unwrap().path.clone()
}

fn size() -> u64 {
    path().metadata().unwrap().len()
}

fn is_closed(fd: c_int) -> bool {
    unsafe { fcntl(fd, F_GETFD) == -1 && *__errno_location() == 9 }
}

static LOCK_MODE: AtomicU8 = AtomicU8::new(0);
static STALLED: AtomicI32 = AtomicI32::new(-1);
static FAIL_TRUNCATE: AtomicBool = AtomicBool::new(false);

// Interpose glibc just as a caller using LD_PRELOAD can.
#[unsafe(export_name = "flock")]
unsafe extern "C" fn simulate_flock(fd: c_int, mode: c_int) -> c_int {
    if LOCK_MODE.load(SeqCst) == 1 {
        unsafe { __errno_location().write(ENOLCK) };
        return -1;
    }
    let next = unsafe { dlsym(RTLD_NEXT, c"flock".as_ptr()) };
    let call: unsafe extern "C" fn(c_int, c_int) -> c_int = unsafe { std::mem::transmute(next) };
    let rc = unsafe { call(fd, mode) };
    if rc == 0 && LOCK_MODE.load(SeqCst) == 2 {
        STALLED.store(fd, SeqCst);
        while LOCK_MODE.load(SeqCst) == 2 {
            thread::sleep(Duration::from_millis(1));
        }
    }
    rc
}

#[unsafe(no_mangle)]
unsafe extern "C" fn ftruncate64(fd: c_int, length: i64) -> c_int {
    if FAIL_TRUNCATE.load(SeqCst) {
        child(|| {
            let mut state = output();
            state.configure().unwrap();
            assert!(
                state.config.is_none(),
                "child must not append during rollback"
            );
        });
        unsafe { __errno_location().write(5) };
        return -1;
    }
    let next = unsafe { dlsym(RTLD_NEXT, c"ftruncate64".as_ptr()) };
    let call: unsafe extern "C" fn(c_int, i64) -> c_int = unsafe { std::mem::transmute(next) };
    unsafe { call(fd, length) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn ftruncate(fd: c_int, length: i64) -> c_int {
    unsafe { ftruncate64(fd, length) }
}

fn rollback(refuse: bool) {
    let mut old = Limits {
        current: 0,
        maximum: 0,
    };
    unsafe {
        signal(25, 1); // ignore SIGXFSZ for RLIMIT_FSIZE
        assert_eq!(getrlimit(1, &mut old), 0);
    }
    submit();
    let original = size();
    assert!(original > 0);
    FAIL_TRUNCATE.store(refuse, SeqCst);
    let limit = Limits {
        current: original + 32,
        ..old
    };
    assert_eq!(unsafe { setrlimit(1, &limit) }, 0);
    for _ in 0..2 {
        submit();
        assert_eq!(size(), original + if refuse { 32 } else { 0 });
    }
    assert_eq!(unsafe { setrlimit(1, &old) }, 0);
    submit();
    if !refuse {
        print!("{}", fs::read_to_string(path()).unwrap());
        return;
    }
    assert_eq!(size(), original + 32);
    for own in 0..3 {
        let parent = path();
        let pid = child(|| {
            let name = format!("child-{}.jsonl", std::process::id());
            if own == 2 {
                fs::hard_link(&parent, &name).unwrap();
            }
            if own != 0 {
                unsafe { env::set_var("NV_CAPTURE_OUT", "child-%p.jsonl") }
            }
            submit();
            if own == 1 {
                assert!(size() > 0)
            } else {
                assert_eq!(parent.metadata().unwrap().len(), original + 32)
            }
        });
        if own == 1 {
            println!("{pid}");
            print!(
                "{}",
                fs::read_to_string(format!("child-{pid}.jsonl")).unwrap()
            );
        }
    }
}

unsafe extern "C-unwind" fn writer(_: *mut c_void) -> *mut c_void {
    submit();
    unsafe { pthread_testcancel() };
    ptr::null_mut()
}

fn stalled_record() {
    let other = File::open(".").unwrap();
    LOCK_MODE.store(2, SeqCst);
    let mut thread = 0;
    assert_eq!(
        unsafe { pthread_create(&mut thread, ptr::null(), writer, ptr::null_mut()) },
        0
    );
    while STALLED.load(SeqCst) < 0 {
        thread::sleep(Duration::from_millis(1));
    }
    let fd = STALLED.load(SeqCst);
    child(|| {
        assert!(is_closed(fd));
        assert!(!is_closed(other.as_raw_fd()));
    });
    assert_eq!(unsafe { pthread_cancel(thread) }, 0);
    LOCK_MODE.store(0, SeqCst);
    let mut result = ptr::null_mut();
    assert_eq!(unsafe { pthread_join(thread, &mut result) }, 0);
    assert_eq!(result.addr(), usize::MAX);
    assert!(output().active.is_none() && is_closed(fd));
    assert!(size() > 0);
}

fn held_lock(timeout: bool) {
    let other = File::create(env::var_os("NV_CAPTURE_OUT").unwrap()).unwrap();
    let lock = |mode| assert_eq!(unsafe { flock(other.as_raw_fd(), mode) }, 0);
    lock(LOCK_EX);
    if timeout {
        submit();
        unsafe { alarm(1) };
        for _ in 0..100 {
            submit();
        }
        assert_eq!(other.metadata().unwrap().len(), 0);
        lock(LOCK_UN);
        submit();
    } else {
        let worker = thread::spawn(submit);
        thread::sleep(Duration::from_millis(200));
        child(|| {});
        assert_eq!(other.metadata().unwrap().len(), 0);
        lock(LOCK_UN);
        worker.join().unwrap();
    }
    assert_ne!(other.metadata().unwrap().len(), 0);
}

fn main() {
    REAL.set(Some(fake)).unwrap();
    unsafe { alarm(10) };
    match env::args().nth(1).unwrap().as_str() {
        "expand" => {
            submit();
            if output().target.is_none() {
                std::process::exit(3)
            }
        }
        "child" => {
            submit();
            let pid = child(submit);
            assert!(fs::metadata(format!("out-{pid}.jsonl")).unwrap().len() > 0);
            let other = File::open(path()).unwrap();
            assert_eq!(unsafe { flock(other.as_raw_fd(), LOCK_EX | LOCK_NB) }, 0);
        }
        "stderr" => {
            unsafe { env::remove_var("NV_CAPTURE_OUT") };
            for dest in ["first", "second"] {
                let file = File::create(dest).unwrap();
                assert_eq!(unsafe { dup2(file.as_raw_fd(), 2) }, 2);
                submit();
            }
            assert!(fs::metadata("first").unwrap().len() > 0);
            assert_eq!(fs::metadata("second").unwrap().len(), 0);
        }
        "pipe" => {
            unsafe { env::remove_var("NV_CAPTURE_OUT") };
            assert!(unsafe { fcntl(2, F_SETPIPE_SZ, 4096) } >= 0);
            for _ in 0..2 {
                capture(&mut vec![0u8; 67396]);
                assert!(output().incomplete.is_none());
            }
        }
        "rollback" => rollback(false),
        "refuse" => rollback(true),
        "stall" => stalled_record(),
        "replace" => {
            submit();
            let first = size();
            assert!(first > 0);
            fs::rename(path(), "original").unwrap();
            symlink("original", path()).unwrap();
            submit();
            assert_eq!(size(), first);
            fs::remove_file(path()).unwrap();
            File::create(path()).unwrap();
            submit();
            assert_eq!(size(), 0);
        }
        "metadata" => {
            let mut state = output();
            state.configure().unwrap();
            let file = File::create("out.jsonl").unwrap();
            let fd = file.as_raw_fd();
            assert!(state
                .verify(file, Err(io::ErrorKind::PermissionDenied.into()))
                .is_none());
            assert!(is_closed(fd));
        }
        "comm" => {
            assert_eq!(unsafe { prctl(15, c"..".as_ptr(), 0, 0, 0) }, 0);
            output().configure().unwrap();
            assert!(path().ends_with("unknown/out.jsonl"));
        }
        "reuse" => {
            let file = File::create(env::var_os("NV_CAPTURE_OUT").unwrap()).unwrap();
            let fd = file.as_raw_fd();
            drop(file);
            submit();
            assert!(is_closed(fd));
            let reused = File::open(path()).unwrap();
            assert_eq!(fd, reused.as_raw_fd());
            assert!(size() > 0);
            child(|| assert!(!is_closed(fd)));
        }
        "unsupported" => {
            LOCK_MODE.store(1, SeqCst);
            submit();
            if size() > 0 {
                std::process::exit(1);
            }
        }
        "held" => held_lock(false),
        "timeout" => held_lock(true),
        "settings" => {
            unsafe { env::set_var("NV_CAPTURE_UVM_ABI", "620") };
            let alloc = || {
                let mut payload = [0u8; 376];
                let mut data = [0u64, 0xc36f << 32, payload.as_mut_ptr() as u64, 0];
                unsafe { ioctl(555, 0xc020462b, data.as_mut_ptr().cast::<c_void>()) };
                let line = fs::read_to_string(path()).unwrap();
                line.split("\"pin\":\"")
                    .nth(1)
                    .unwrap()
                    .split('"')
                    .next()
                    .unwrap()
                    .len()
                    / 2
            };
            assert_eq!(alloc(), 376);
            assert!(output().config.as_ref().unwrap().per_process);
            child(|| {
                unsafe {
                    env::set_var("NV_CAPTURE_OUT", "different.jsonl");
                    env::remove_var("NV_CAPTURE_UVM_ABI");
                }
                assert_eq!(alloc(), 368);
                assert!(path().ends_with("different.jsonl"));
                assert!(!output().config.as_ref().unwrap().per_process);
            });
        }
        "cloexec" => {
            let mut state = output();
            state.configure().unwrap();
            let file = state.open_record().unwrap();
            let flags = unsafe { fcntl(file.as_raw_fd(), F_GETFD) };
            assert!(flags >= 0 && flags & 1 != 0);
        }
        _ => panic!("unknown probe"),
    }
}
