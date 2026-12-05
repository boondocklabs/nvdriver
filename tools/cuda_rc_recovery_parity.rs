// SPDX-License-Identifier: MIT
//! CUDA context recovery after an illegal-address error.
//! Build: rustc --edition=2024 -O tools/cuda_rc_recovery_parity.rs -o target/hardware-hello/cuda-rc-recovery-parity

mod cuda_uvm_probe;

use cuda_uvm_probe::{
    argument, entry_points, Context, Device, DevicePtr, Function, Library, Module, Status, Stream,
};
use std::{
    env,
    ffi::{c_char, c_int, c_uint, c_void, CStr, OsStr},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    ptr,
};

const WORDS: usize = 1024;
const BYTES: usize = WORDS * size_of::<u32>();
const PHASE1_SEED: u32 = 0x11223344;
const PHASE3_SEED: u32 = 0x55667788;
const ILLEGAL_VA: DevicePtr = 0x00deadbe0000;
const ILLEGAL_ADDRESS: Status = 700;
const SIGALRM: c_int = 14;

unsafe extern "C" {
    fn signal(signum: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn alarm(seconds: c_uint) -> c_uint;
    fn write(fd: c_int, buf: *const c_void, length: usize) -> isize;
    fn _exit(status: c_int) -> !;
    fn dlerror() -> *const c_char;
}

const PTX: &CStr = c".version 6.0
.target sm_70
.address_size 64

.visible .entry fill_pattern_u32(
    .param .u64 dst_ptr,
    .param .u32 count,
    .param .u32 seed
) {
    .reg .u32 %r<8>;
    .reg .u64 %rd<4>;
    .reg .pred %p<2>;
    ld.param.u64 %rd1, [dst_ptr];
    ld.param.u32 %r1, [count];
    ld.param.u32 %r2, [seed];
    mov.u32 %r3, %ctaid.x;
    mov.u32 %r4, %ntid.x;
    mov.u32 %r5, %tid.x;
    mad.lo.u32 %r6, %r3, %r4, %r5;
    setp.ge.u32 %p1, %r6, %r1;
    @%p1 bra DONE;
    mul.lo.u32 %r7, %r6, 2654435761;
    xor.b32 %r7, %r7, %r2;
    xor.b32 %r7, %r7, 0xA5A55A5A;
    mul.wide.u32 %rd2, %r6, 4;
    add.u64 %rd3, %rd1, %rd2;
    st.global.u32 [%rd3], %r7;
DONE:
    ret;
}

.visible .entry trigger_illegal_write(
    .param .u64 bad_ptr
) {
    .reg .u32 %r<2>;
    .reg .u64 %rd<2>;
    ld.param.u64 %rd1, [bad_ptr];
    mov.u32 %r1, 0xDEADBEEF;
    st.global.u32 [%rd1], %r1;
    ret;
}
";

entry_points! {
    Api {
        init: fn(u32) = c"cuInit";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
        synchronize: fn() = c"cuCtxSynchronize";
        alloc: fn(*mut DevicePtr, usize) = c"cuMemAlloc_v2";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        module: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        unload: fn(Module) = c"cuModuleUnload";
        function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        launch: fn(Function, u32, u32, u32, u32, u32, u32, u32,
            Stream, *mut *mut c_void, *mut *mut c_void) = c"cuLaunchKernel";
    }
}

extern "C" fn on_alarm(_: c_int) {
    const MESSAGE: &[u8] = b"{\"passed\":false,\"error\":\"watchdog_timeout\"}\n";
    // Use only async-signal-safe calls. CUDA may be blocked with locks held.
    unsafe {
        write(1, MESSAGE.as_ptr().cast(), MESSAGE.len());
        _exit(124);
    }
}

struct Watchdog;

impl Watchdog {
    fn start() -> Self {
        unsafe { signal(SIGALRM, on_alarm) };
        Self::arm(30);
        Self
    }

    fn arm(seconds: c_uint) {
        unsafe { alarm(seconds) };
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        Self::arm(0);
    }
}

fn load() -> Result<(Library, Api), String> {
    let library = Library::open_path(c"libcuda.so.1", false)
        .map_err(|error| format!("dlopen(libcuda.so.1) failed: {error}"))?;
    let api = Api::load(&library).map_err(|error| {
        let Some(name) = error.strip_prefix("missing symbol: ") else {
            return error;
        };
        // Library::symbol does not consume dlerror when lookup fails.
        let detail = unsafe { dlerror() };
        if detail.is_null() {
            error
        } else {
            format!(
                "dlsym({name}) failed: {}",
                unsafe { CStr::from_ptr(detail) }.to_string_lossy()
            )
        }
    })?;
    Ok((library, api))
}

fn fnv_words(words: impl IntoIterator<Item = u32>) -> u32 {
    words.into_iter().fold(2166136261u32, |hash, word| {
        (hash ^ word).wrapping_mul(16777619)
    })
}

fn expected_digest(seed: u32) -> u32 {
    fnv_words((0..WORDS as u32).map(|index| index.wrapping_mul(2654435761) ^ seed ^ 0xa5a55a5a))
}

fn status(rc: Status) -> Result<(), Status> {
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

#[derive(Default)]
struct Phase {
    digest: u32,
    rc: Status,
    ok: bool,
}

fn run_healthy(api: &Api, mut seed: u32) -> Phase {
    let mut module = ptr::null_mut();
    let load = unsafe { (api.module)(&mut module, PTX.as_ptr().cast()) };
    if load != 0 {
        return Phase {
            rc: load,
            ..Phase::default()
        };
    }
    let mut device_buffer = 0;
    let mut host = [0; WORDS];
    let result = (|| {
        let mut fill = ptr::null_mut();
        unsafe {
            status((api.function)(
                &mut fill,
                module,
                c"fill_pattern_u32".as_ptr(),
            ))?;
            status((api.alloc)(&mut device_buffer, BYTES))?;
        }
        let mut count = WORDS as u32;
        let mut params = [
            argument(&mut device_buffer),
            argument(&mut count),
            argument(&mut seed),
        ];
        let result = unsafe {
            status((api.launch)(
                fill,
                (WORDS as u32).div_ceil(256),
                1,
                1,
                256,
                1,
                1,
                0,
                ptr::null_mut(),
                params.as_mut_ptr(),
                ptr::null_mut(),
            ))
            .and_then(|()| status((api.synchronize)()))
            .and_then(|()| {
                status((api.download)(
                    host.as_mut_ptr().cast(),
                    device_buffer,
                    BYTES,
                ))
            })
        };
        unsafe { (api.free)(device_buffer) };
        result
    })();

    unsafe { (api.unload)(module) };
    match result {
        Ok(()) => {
            let digest = fnv_words(host);
            Phase {
                digest,
                rc: 0,
                ok: digest == expected_digest(seed),
            }
        }
        Err(rc) => Phase {
            rc,
            ..Phase::default()
        },
    }
}

struct Fault {
    launch: Status,
    sync: Status,
    destroy: Status,
}

fn run_fault(api: &Api, context: Context) -> Fault {
    let mut module = ptr::null_mut();
    let launch = (|| {
        let mut function = ptr::null_mut();
        let mut address = ILLEGAL_VA;
        let mut args = [argument(&mut address)];
        unsafe {
            status((api.module)(&mut module, PTX.as_ptr().cast()))?;
            status((api.function)(
                &mut function,
                module,
                c"trigger_illegal_write".as_ptr(),
            ))?;
            status((api.launch)(
                function,
                1,
                1,
                1,
                1,
                1,
                1,
                0,
                ptr::null_mut(),
                args.as_mut_ptr(),
                ptr::null_mut(),
            ))
        }
    })();
    Watchdog::arm(20);
    let sync = launch.and_then(|()| status(unsafe { (api.synchronize)() }));
    Watchdog::arm(30);
    let destroy = unsafe {
        if !module.is_null() {
            (api.unload)(module);
        }
        (api.destroy)(context)
    };
    Fault {
        launch: launch.err().unwrap_or(0),
        sync: sync.err().unwrap_or(0),
        destroy,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    All,
    FaultOnly,
    Phase3Child,
}

fn initial_context(api: &Api, child: bool) -> Result<(Device, Context), u8> {
    let prefix = if child { "child " } else { "" };
    let rc = unsafe { (api.init)(0) };
    if rc != 0 {
        eprintln!("{prefix}cuInit failed: {rc}");
        return Err(if child { 10 } else { 1 });
    }
    let mut device = 0;
    let rc = unsafe { (api.device)(&mut device, 0) };
    if rc != 0 {
        eprintln!("{prefix}cuDeviceGet failed: {rc}");
        return Err(if child { 11 } else { 1 });
    }
    let mut context = ptr::null_mut();
    let rc = unsafe { (api.create)(&mut context, 0, device) };
    if rc != 0 {
        let label = if child { "child" } else { "Phase 1" };
        eprintln!("{label} cuCtxCreate failed: {rc}");
        return Err(if child { 12 } else { 1 });
    }
    Ok((device, context))
}

fn fresh_process(program: &OsStr) -> Option<u32> {
    let executable = env::current_exe().unwrap_or_else(|_| PathBuf::from(program));
    let output = Command::new(executable)
        .arg("--phase3-only")
        .stderr(Stdio::inherit())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&output.stdout).ok()?;
    let value = text
        .trim_end()
        .strip_prefix("CHILD_PHASE3 ok=1 rc=0 digest=0x")?;
    u32::from_str_radix(value, 16).ok()
}

fn execute(api: &Api, mode: Mode, watchdog: Watchdog, program: &OsStr) -> u8 {
    let child = mode == Mode::Phase3Child;
    let (device, context) = match initial_context(api, child) {
        Ok(value) => value,
        Err(code) => return code,
    };
    if child {
        let Phase { ok, rc, digest } = run_healthy(api, PHASE3_SEED);
        unsafe { (api.destroy)(context) };
        drop(watchdog);
        println!(
            "CHILD_PHASE3 ok={} rc={rc} digest=0x{digest:08x}",
            u8::from(ok)
        );
        return if ok { 0 } else { 13 };
    }

    let Phase {
        ok: phase1_ok,
        rc,
        digest: phase1_digest,
    } = run_healthy(api, PHASE1_SEED);
    if !phase1_ok {
        eprintln!(
            "Phase 1 failed: rc={rc} digest=0x{phase1_digest:08x} expected=0x{:08x}",
            expected_digest(PHASE1_SEED)
        );
        unsafe { (api.destroy)(context) };
        return 1;
    }

    let fault = run_fault(api, context);
    if mode == Mode::FaultOnly {
        drop(watchdog);
        println!(
            "FAULT_ONLY fault_sync_rc={} destroy_ctx1_rc={}",
            fault.sync, fault.destroy
        );
        return u8::from(fault.sync != ILLEGAL_ADDRESS);
    }

    let mut next = ptr::null_mut();
    let create = unsafe { (api.create)(&mut next, 0, device) };
    let same = if create == 0 {
        let phase = run_healthy(api, PHASE3_SEED);
        unsafe { (api.destroy)(next) };
        phase
    } else {
        Phase::default()
    };
    let fresh = if same.ok {
        None
    } else {
        fresh_process(program)
    };
    let phase3_ok = same.ok || fresh.is_some();
    let phase3_digest = if same.ok {
        same.digest
    } else {
        fresh.unwrap_or(0)
    };
    let passed = fault.sync == ILLEGAL_ADDRESS && phase3_ok;

    drop(watchdog);
    println!(
        concat!(
            r#"{{"passed":{},"phase1_ok":true,"phase1_digest":"0x{:08x}","#,
            r#""fault_launch_rc":{},"fault_sync_rc":{},"destroy_ctx1_rc":{},"#,
            r#""same_proc_create_rc":{},"same_proc_run_rc":{},"same_proc_ok":{},"#,
            r#""fresh_proc_ok":{},"phase3_ok":{},"phase3_digest":"0x{:08x}"}}"#,
        ),
        passed,
        phase1_digest,
        fault.launch,
        fault.sync,
        fault.destroy,
        create,
        same.rc,
        same.ok,
        fresh.is_some(),
        phase3_ok,
        phase3_digest,
    );
    u8::from(!passed)
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let mode = match (args.next().as_deref(), args.next()) {
        (None, None) => Mode::All,
        (Some(arg), None) if arg == "--phase3-only" => Mode::Phase3Child,
        (Some(arg), None) if arg == "--fault-only" => Mode::FaultOnly,
        _ => {
            eprintln!(
                "usage: {} [--fault-only | --phase3-only]",
                program.to_string_lossy()
            );
            return 2.into();
        }
    };
    let watchdog = Watchdog::start();
    let (_library, api) = match load() {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("{error}");
            return 2.into();
        }
    };
    execute(&api, mode, watchdog, &program).into()
}
