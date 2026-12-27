// SPDX-License-Identifier: MIT
//! Multi-process CUDA soak, worker termination, and fresh-context recovery.
//! Build: rustc --edition=2024 -O tools/cuda_soak_fault_lifecycle_test.rs -o target/hardware-hello/cuda-soak-fault-lifecycle-test

mod cuda_recovery_probe;
mod cuda_uvm_probe;

use cuda_recovery_probe::{expected_digest, fnv_word, fnv_words, load, Watchdog, FNV_OFFSET};
use cuda_uvm_probe::{
    argument, entry_points, Context, Device, DevicePtr, Function, Library, Module, Status, Stream,
};
use std::{
    env,
    ffi::{c_char, c_int, c_ulong, c_void, CStr, CString, OsStr},
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    ptr, thread,
    time::Duration,
};

const DEFAULT_ROUNDS: u32 = 3;
const DEFAULT_WORDS: u32 = 4096;
const DEFAULT_TIMEOUT: u32 = 60;
const ILLEGAL_VA: DevicePtr = 0x00deadbe0000;
const SIGKILL: i32 = 9;

unsafe extern "C" {
    fn strtoul(value: *const c_char, end: *mut *mut c_char, base: c_int) -> c_ulong;
    fn atoi(value: *const c_char) -> c_int;
    fn __errno_location() -> *mut c_int;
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

.visible .entry spin_kernel(
    .param .u64 out_ptr,
    .param .u32 iters
) {
    .reg .u32 %r<4>;
    .reg .u64 %rd<2>;
    .reg .pred %p<2>;
    ld.param.u64 %rd1, [out_ptr];
    ld.param.u32 %r1, [iters];
    mov.u32 %r2, 0;
    mov.u32 %r3, 0;
LOOP:
    setp.ge.u32 %p1, %r2, %r1;
    @%p1 bra EXIT;
    add.u32 %r3, %r3, %r2;
    add.u32 %r2, %r2, 1;
    bra LOOP;
EXIT:
    st.global.u32 [%rd1], %r3;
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
        count: fn(*mut i32) = c"cuDeviceGetCount";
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

struct Session<'a> {
    api: &'a Api,
    context: Context,
    module: Module,
    buffer: Option<DevicePtr>,
    cleanup: bool,
}

impl<'a> Session<'a> {
    fn open(
        api: &'a Api,
        device_ordinal: i32,
        symbol: &CStr,
        first_error: u8,
        cleanup: bool,
    ) -> Result<(Self, Function), u8> {
        let mut dev = 0;
        let mut session = Self {
            api,
            context: ptr::null_mut(),
            module: ptr::null_mut(),
            buffer: None,
            cleanup,
        };
        let mut function = ptr::null_mut();
        unsafe {
            step((api.init)(0), first_error)?;
            step((api.device)(&mut dev, device_ordinal), first_error + 1)?;
            let mut ctx = ptr::null_mut();
            step((api.create)(&mut ctx, 0, dev), first_error + 2)?;
            session.context = ctx;
            let mut module = ptr::null_mut();
            step(
                (api.module)(&mut module, PTX.as_ptr().cast()),
                first_error + 3,
            )?;
            session.module = module;
            step(
                (api.function)(&mut function, module, symbol.as_ptr()),
                first_error + 4,
            )?;
        }
        Ok((session, function))
    }

    fn alloc(&mut self, bytes: usize, error: u8) -> Result<DevicePtr, u8> {
        let mut address = 0;
        step(unsafe { (self.api.alloc)(&mut address, bytes) }, error)?;
        self.buffer = Some(address);
        Ok(address)
    }

    fn launch(
        &self,
        function: Function,
        grid: u32,
        block: u32,
        args: &mut [*mut c_void],
    ) -> Status {
        unsafe {
            (self.api.launch)(
                function,
                grid,
                1,
                1,
                block,
                1,
                1,
                0,
                ptr::null_mut(),
                args.as_mut_ptr(),
                ptr::null_mut(),
            )
        }
    }
}

impl Session<'_> {
    fn finish(&mut self, mut rc: Status) -> Status {
        if std::mem::take(&mut self.cleanup) {
            let mut record = |error| {
                if rc == 0 {
                    rc = error;
                }
            };
            unsafe {
                if let Some(address) = self.buffer {
                    record((self.api.free)(address));
                }
                if !self.module.is_null() {
                    record((self.api.unload)(self.module));
                }
                if !self.context.is_null() {
                    record((self.api.destroy)(self.context));
                }
            }
        }
        rc
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.finish(0);
    }
}

fn step(rc: Status, error: u8) -> Result<(), u8> {
    if rc == 0 {
        Ok(())
    } else {
        Err(error)
    }
}

fn worker_launch(api: &Api, ordinal: i32, words: u32, mut seed: u32) -> Result<(), u8> {
    if words == 0 {
        return Err(9);
    }
    let (mut session, function) = Session::open(api, ordinal, c"fill_pattern_u32", 10, true)?;
    let bytes = words as usize * size_of::<u32>();
    let mut address = session.alloc(bytes, 15)?;
    let mut count = words;
    let mut args = [
        argument(&mut address),
        argument(&mut count),
        argument(&mut seed),
    ];
    let mut rc = session.launch(function, words.wrapping_add(255) / 256, 256, &mut args);
    if rc == 0 {
        rc = unsafe { (api.synchronize)() };
    }
    let mut host = Vec::<u32>::new();
    host.try_reserve_exact(words as usize).map_err(|_| 16_u8)?;
    host.resize(words as usize, 0);
    if rc == 0 {
        rc = unsafe { (api.download)(host.as_mut_ptr().cast(), address, bytes) };
    }
    step(session.finish(rc), 17)?;
    let actual = fnv_words(host);
    let expected = expected_digest(words, seed);
    if actual != expected {
        eprintln!(
            "worker_launch dev={ordinal} digest mismatch got=0x{actual:08x} exp=0x{expected:08x}"
        );
        return Err(18);
    }
    println!("0x{actual:08x}");
    Ok(())
}

fn worker_sigkill(api: &Api, ordinal: i32) -> Result<(), u8> {
    let (mut session, function) = Session::open(api, ordinal, c"spin_kernel", 20, false)?;
    let mut address = session.alloc(size_of::<u32>(), 25)?;
    let mut iterations = 0x7fffffff_u32;
    let mut args = [argument(&mut address), argument(&mut iterations)];
    step(session.launch(function, 1, 1, &mut args), 26)?;
    // Send readiness only after CUDA has accepted the asynchronous launch.
    {
        let mut stdout = io::stdout().lock();
        stdout
            .write_all(b"R")
            .and_then(|()| stdout.flush())
            .map_err(|_| 27_u8)?;
    }
    unsafe { (api.synchronize)() };
    Ok(())
}

fn worker_fault(api: &Api, ordinal: i32) -> Result<(), u8> {
    let (mut session, function) = Session::open(api, ordinal, c"trigger_illegal_write", 30, false)?;
    let mut address = ILLEGAL_VA;
    let mut rc = session.launch(function, 1, 1, &mut [argument(&mut address)]);
    if rc == 0 {
        rc = unsafe { (api.synchronize)() };
    }
    session.cleanup = true;
    drop(session);
    println!("{rc}");
    if rc != 0 {
        Ok(())
    } else {
        Err(35)
    }
}

fn worker_count(api: &Api) -> Result<(), u8> {
    let mut count = 0;
    unsafe {
        step((api.init)(0), 40)?;
        step((api.count)(&mut count), 41)?;
    }
    println!("{count}");
    Ok(())
}

struct Worker(Child);

impl Worker {
    fn spawn(executable: &Path, args: &[&str]) -> io::Result<Self> {
        Command::new(executable)
            .args(args)
            .stdout(Stdio::piped())
            .spawn()
            .map(Self)
    }

    fn launch(executable: &Path, ordinal: u32, words: u32, seed: u32) -> io::Result<Self> {
        Self::spawn(
            executable,
            &[
                "--worker-launch",
                &ordinal.to_string(),
                &words.to_string(),
                &seed.to_string(),
            ],
        )
    }

    fn capture(&mut self) -> io::Result<(ExitStatus, Vec<u8>)> {
        let mut output = Vec::new();
        if let Some(stdout) = self.0.stdout.take() {
            stdout.take(63).read_to_end(&mut output)?;
        }
        Ok((self.0.wait()?, output))
    }

    fn kill_running(&mut self) -> io::Result<()> {
        self.0.kill()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // A failed worker must not leave other workers or pipes behind.
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.kill_running();
            let _ = self.0.wait();
        }
    }
}

fn digest_from_output(output: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(output).ok()?.trim();
    u32::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

fn verify_fresh(executable: &Path, gpu: u32, words: u32, seed: u32) -> Option<u32> {
    let (status, output) = Worker::launch(executable, gpu, words, seed)
        .ok()?
        .capture()
        .ok()?;
    let digest = digest_from_output(&output)?;
    (status.success() && digest == expected_digest(words, seed)).then_some(digest)
}

fn check_sigkill(executable: &Path, gpu: u32, words: u32) -> Option<u32> {
    let mut worker = Worker::spawn(executable, &["--worker-sigkill", &gpu.to_string()]).ok()?;
    let mut marker = [0];
    worker.0.stdout.take()?.read_exact(&mut marker).ok()?;
    if marker != [b'R'] {
        return None;
    }
    thread::sleep(Duration::from_millis(5));
    worker.kill_running().ok()?;
    if worker.0.wait().ok()?.signal() != Some(SIGKILL) {
        return None;
    }
    verify_fresh(executable, gpu, words, 0x51600000 ^ gpu.wrapping_mul(0x101))
}

fn check_fault(executable: &Path, gpu: u32, words: u32) -> Option<u32> {
    let (status, _) = Worker::spawn(executable, &["--worker-xid31", &gpu.to_string()])
        .ok()?
        .capture()
        .ok()?;
    if !status.success() {
        return None;
    }
    verify_fresh(executable, gpu, words, 0x31f00000 ^ gpu.wrapping_mul(0x131))
}

#[derive(Clone, Copy)]
struct Settings {
    rounds: u32,
    words: u32,
    timeout: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rounds: DEFAULT_ROUNDS,
            words: DEFAULT_WORDS,
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

fn parse_unsigned(value: &OsStr) -> Option<u32> {
    if matches!(value.as_bytes().first(), None | Some(b'-' | b'+')) {
        return None;
    }
    let value = CString::new(value.as_bytes()).ok()?;
    let mut end = ptr::null_mut();
    unsafe {
        *__errno_location() = 0;
        let number = strtoul(value.as_ptr(), &mut end, 10);
        if *__errno_location() != 0 || end.is_null() || *end != 0 {
            return None;
        }
        u32::try_from(number).ok()
    }
}

fn settings(args: &[std::ffi::OsString]) -> Result<Settings, String> {
    let mut settings = Settings::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (target, minimum, error) = match arg.as_bytes() {
            b"--rounds" => (&mut settings.rounds, 0, "invalid --rounds value"),
            b"--words" => (
                &mut settings.words,
                1,
                "invalid --words value (must be >= 1)",
            ),
            b"--timeout" => (
                &mut settings.timeout,
                1,
                "invalid --timeout value (must be >= 1)",
            ),
            _ => return Err(format!("unknown argument: {}", arg.to_string_lossy())),
        };
        *target = args
            .next()
            .and_then(|arg| parse_unsigned(arg))
            .filter(|&value| value >= minimum)
            .ok_or(error)?;
    }
    Ok(settings)
}

fn count_for_parent(executable: &Path) -> Result<i32, i32> {
    let (status, output) = Worker::spawn(executable, &["--worker-count"])
        .map_err(|_| -1)?
        .capture()
        .map_err(|_| -1)?;
    if !status.success() {
        return Err(status.code().unwrap_or(-1));
    }
    let count = CString::new(output).map_err(|_| -1)?;
    Ok(unsafe { atoi(count.as_ptr()) })
}

enum RoundFailure {
    Spawn(io::Error),
    Worker {
        gpu: u32,
        status: Option<ExitStatus>,
    },
    Digest {
        gpu: u32,
    },
}

fn soak_round(
    executable: &Path,
    words: u32,
    round: u32,
    gpus: u32,
    digest: &mut u32,
) -> Result<(), RoundFailure> {
    let mut jobs = Vec::with_capacity(gpus as usize);
    for gpu in 0..gpus {
        let seed = 0x10000000 ^ round.wrapping_mul(0x10001) ^ gpu.wrapping_mul(0x101);
        let worker = Worker::launch(executable, gpu, words, seed).map_err(RoundFailure::Spawn)?;
        jobs.push((worker, seed));
    }
    for (gpu, (worker, seed)) in jobs.iter_mut().enumerate() {
        let gpu = gpu as u32;
        let (status, output) = worker
            .capture()
            .map_err(|_| RoundFailure::Worker { gpu, status: None })?;
        if !status.success() {
            return Err(RoundFailure::Worker {
                gpu,
                status: Some(status),
            });
        }
        let expected = expected_digest(words, *seed);
        if digest_from_output(&output) != Some(expected) {
            return Err(RoundFailure::Digest { gpu });
        }
        *digest = fnv_word(*digest, expected);
    }
    Ok(())
}

fn run_parent(executable: &Path, settings: Settings) -> u8 {
    let _watchdog = Watchdog::start(settings.timeout);
    let gpu_count = match count_for_parent(executable) {
        Ok(count) => count,
        Err(rc) => {
            println!(r#"{{"passed":false,"error":"gpu_count_failed","rc":{rc}}}"#);
            return 1;
        }
    };
    if !(1..=64).contains(&gpu_count) {
        println!(r#"{{"passed":false,"error":"no_visible_gpus","gpu_count":{gpu_count}}}"#);
        return 1;
    }

    let gpu_count = gpu_count as u32;
    let words = settings.words;
    let mut digest = FNV_OFFSET;
    for round in 0..settings.rounds {
        match soak_round(executable, words, round, gpu_count, &mut digest) {
            Ok(()) => {}
            Err(failure) => {
                match failure {
                    RoundFailure::Spawn(error) => {
                        // EMFILE and ENFILE are reported by pipe creation.
                        let label = if matches!(error.raw_os_error(), Some(23 | 24)) {
                            "pipe_failed"
                        } else {
                            "fork_failed"
                        };
                        println!(r#"{{"passed":false,"error":"{label}"}}"#);
                    }
                    RoundFailure::Worker { gpu, status } => {
                        let (exited, code, signal) = match status {
                            None => (1, 0, 0),
                            Some(status) => (
                                u8::from(status.code().is_some()),
                                status.code().unwrap_or(-1),
                                status.signal().unwrap_or(0),
                            ),
                        };
                        println!(
                            r#"{{"passed":false,"error":"phase1_worker_failed","round":{round},"gpu":{gpu},"exited":{exited},"code":{code},"sig":{signal}}}"#
                        );
                    }
                    RoundFailure::Digest { gpu } => {
                        println!(
                            r#"{{"passed":false,"error":"phase1_digest_mismatch","round":{round},"gpu":{gpu}}}"#
                        );
                    }
                }
                return 1;
            }
        }
    }
    for gpu in 0..gpu_count {
        let Some(result) = check_sigkill(executable, gpu, words) else {
            println!(r#"{{"passed":false,"error":"phase2_sigkill_recovery_failed","gpu":{gpu}}}"#);
            return 1;
        };
        digest = fnv_word(digest, result);
    }
    for gpu in 0..gpu_count {
        let Some(result) = check_fault(executable, gpu, words) else {
            println!(r#"{{"passed":false,"error":"phase3_xid31_recovery_failed","gpu":{gpu}}}"#);
            return 1;
        };
        digest = fnv_word(digest, result);
    }
    println!(
        r#"{{"passed":true,"gpu_count":{gpu_count},"rounds":{},"words":{words},"sigkill_recovered":true,"xid31_recovered":true,"digest":"0x{digest:08x}"}}"#,
        settings.rounds,
    );
    0
}

enum WorkerMode {
    Count,
    Launch(i32, u32, u32),
    Kill(i32),
    Fault(i32),
}

fn worker_mode(args: &[std::ffi::OsString]) -> Option<WorkerMode> {
    fn ordinal(arg: &OsStr) -> i32 {
        let arg = CString::new(arg.as_bytes()).expect("argv cannot contain NUL bytes");
        unsafe { atoi(arg.as_ptr()) }
    }
    fn worker_number(arg: &OsStr) -> u32 {
        let arg = CString::new(arg.as_bytes()).expect("argv cannot contain NUL bytes");
        unsafe { strtoul(arg.as_ptr(), ptr::null_mut(), 10) as u32 }
    }
    match args {
        [command, ..] if command == "--worker-count" => Some(WorkerMode::Count),
        [command, device, words, seed, ..] if command == "--worker-launch" => Some(
            WorkerMode::Launch(ordinal(device), worker_number(words), worker_number(seed)),
        ),
        [command, device, ..] if command == "--worker-sigkill" => {
            Some(WorkerMode::Kill(ordinal(device)))
        }
        [command, device, ..] if command == "--worker-xid31" => {
            Some(WorkerMode::Fault(ordinal(device)))
        }
        _ => None,
    }
}

fn run_worker(mode: WorkerMode) -> u8 {
    if !matches!(mode, WorkerMode::Count) {
        Watchdog::arm(DEFAULT_TIMEOUT);
    }
    let (_library, api) = match load(Api::load) {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("{error}");
            return 2;
        }
    };
    match mode {
        WorkerMode::Count => worker_count(&api),
        WorkerMode::Launch(device, words, seed) => worker_launch(&api, device, words, seed),
        WorkerMode::Kill(device) => worker_sigkill(&api, device),
        WorkerMode::Fault(device) => worker_fault(&api, device),
    }
    .err()
    .unwrap_or(0)
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let args: Vec<_> = args.collect();
    if let Some(mode) = worker_mode(&args) {
        return run_worker(mode).into();
    }
    match settings(&args) {
        Ok(settings) => {
            let executable = env::current_exe().unwrap_or_else(|_| PathBuf::from(program));
            run_parent(&executable, settings).into()
        }
        Err(error) => {
            eprintln!("{error}");
            2.into()
        }
    }
}
