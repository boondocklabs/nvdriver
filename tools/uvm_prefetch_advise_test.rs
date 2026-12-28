// SPDX-License-Identifier: MIT
//! GV100 parity for managed-memory advice, range attributes and prefetch.
//! Build: rustc --edition=2024 -O tools/uvm_prefetch_advise_test.rs -o target/hardware-hello/uvm-prefetch-advise-test
//! Run: target/hardware-hello/uvm-prefetch-advise-test [pci-bdf] [--mode full|prefetched-only|unprefetched-only]

mod cuda_uvm_probe;

use cuda_uvm_probe::*;
use std::{
    env,
    ffi::{CStr, CString, OsString},
    os::unix::ffi::OsStrExt,
    process::ExitCode,
    ptr,
};

const CPU: Device = -1;
const INVALID_DEVICE: Device = -2;

const SET_READ_MOSTLY: i32 = 1;
const UNSET_READ_MOSTLY: i32 = 2;
const SET_PREFERRED_LOCATION: i32 = 3;
const UNSET_PREFERRED_LOCATION: i32 = 4;
const SET_ACCESSED_BY: i32 = 5;
const UNSET_ACCESSED_BY: i32 = 6;

const READ_MOSTLY: i32 = 1;
const PREFERRED_LOCATION: i32 = 2;
const ACCESSED_BY: i32 = 3;
const LAST_PREFETCH_LOCATION: i32 = 4;
const PTX_MULTIPAGE_RW: &CStr = c".version 6.0
.target sm_70
.address_size 64
.visible .entry multipage_uvm_rw(
    .param .u64 base_ptr,
    .param .u64 sum_ptr,
    .param .u32 salt
) {
    .reg .u32 %r<9>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    ld.param.u64 %rd1, [base_ptr];
    ld.param.u64 %rd2, [sum_ptr];
    ld.param.u32 %r8, [salt];
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %tid.x;
    shl.b32 %r3, %r1, 10;
    add.u32 %r3, %r3, %r2;
    mul.wide.u32 %rd3, %r3, 4;
    add.u64 %rd4, %rd1, %rd3;
    ld.global.u32 %r4, [%rd4];
    xor.b32 %r5, %r4, %r8;
    add.u32 %r5, %r5, %r1;
    st.global.u32 [%rd4], %r5;
    setp.eq.u32 %p1, %r2, 0;
    @!%p1 bra DONE;
    add.u32 %r6, %r1, 1;
    atom.global.add.u32 %r7, [%rd2], %r6;
DONE:
    ret;
}
";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Full,
    Prefetched,
    Unprefetched,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Prefetched => "prefetched-only",
            Self::Unprefetched => "unprefetched-only",
        }
    }
}

fn arguments() -> Result<(CString, Mode), String> {
    let mut args = env::args_os().skip(1);
    let mut bdf = OsString::new();
    let mut mode = OsString::from("full");
    while let Some(arg) = args.next() {
        if arg == "--mode" {
            mode = args.next().ok_or(
                "missing value for --mode (expected full, prefetched-only, or unprefetched-only)",
            )?;
        } else if arg.as_bytes().starts_with(b"-") {
            return Err(format!("unknown option: {}", arg.to_string_lossy()));
        } else if arg.is_empty() {
            return Err("empty PCI BDF argument".into());
        } else if !bdf.is_empty() {
            return Err(format!(
                "unexpected extra positional argument: {}",
                arg.to_string_lossy()
            ));
        } else {
            bdf = arg;
        }
    }
    let mode = match mode.as_bytes() {
        b"full" => Mode::Full,
        b"prefetched-only" => Mode::Prefetched,
        b"unprefetched-only" => Mode::Unprefetched,
        _ => {
            return Err(format!(
                "unknown --mode '{}' (expected full, prefetched-only, or unprefetched-only)",
                mode.to_string_lossy()
            ))
        }
    };
    Ok((
        CString::new(bdf.as_bytes()).expect("arguments cannot contain null bytes"),
        mode,
    ))
}

struct Workload<'a> {
    cuda: &'a Cuda,
    advice: &'a Advice,
    device: Device,
    stream: Stream,
    function: Function,
    buffer: DevicePtr,
    sum: DevicePtr,
}

impl Workload<'_> {
    fn attribute<T>(
        &self,
        kind: i32,
        address: DevicePtr,
        length: usize,
        mut result: T,
    ) -> Result<T, Failure> {
        check("cuMemRangeGetAttribute", unsafe {
            (self.advice.attribute)(argument(&mut result), size_of::<T>(), kind, address, length)
        })?;
        Ok(result)
    }

    fn advise(
        &self,
        address: DevicePtr,
        length: usize,
        kind: i32,
        device: Device,
    ) -> Result<(), Failure> {
        check("cuMemAdvise", unsafe {
            (self.advice.advise)(address, length, kind, device)
        })
    }

    fn prefetch(&self, device: Device) -> Result<(), Failure> {
        for (address, bytes) in [(self.buffer, TEST_BYTES), (self.sum, PAGE_BYTES)] {
            check("cuMemPrefetchAsync", unsafe {
                (self.advice.prefetch)(address, bytes, device, self.stream)
            })?;
        }
        Ok(())
    }

    fn launch(&self, mut salt: u32) -> Result<(), Failure> {
        let mut buffer = self.buffer;
        let mut sum = self.sum;
        self.cuda.launch_pages(
            self.function,
            self.stream,
            &mut [
                argument(&mut buffer),
                argument(&mut sum),
                argument(&mut salt),
            ],
        )
    }

    fn sync(&self) -> Result<(), Failure> {
        check("cuStreamSynchronize(stream)", unsafe {
            (self.advice.stream_sync)(self.stream)
        })
    }

    fn summary(&self, expected: impl Fn(u32, u32) -> u32) -> (u32, u32, u32) {
        // The caller has synchronized the stream and owns the managed allocations.
        let (mismatches, digest) = unsafe { verify_pages(self.buffer, expected) };
        (
            mismatches,
            unsafe { word(self.sum).read_volatile() },
            digest,
        )
    }

    fn initialize(&self, pattern: u32) {
        unsafe {
            word(self.sum).write_volatile(0);
            update_pages(self.buffer, |index, _| pattern ^ index as u32);
        }
    }

    fn single_pass(&self, mode: Mode) -> Result<(u32, u32, u32), Failure> {
        const PATTERN: u32 = 0x24680000;
        const SALT: u32 = 0xA5A55A5A;
        self.initialize(PATTERN);
        if mode == Mode::Prefetched {
            self.prefetch(self.device)?;
        }
        self.launch(SALT)?;
        self.sync()?;
        Ok(self.summary(|index, page| ((PATTERN ^ index) ^ SALT) + page))
    }

    fn full(&self) -> Result<FullResults, Failure> {
        let attr = |kind| self.attribute(kind, self.buffer, TEST_BYTES, -99i32);
        let init_read_mostly = attr(READ_MOSTLY)?;
        let init_pref_loc = attr(PREFERRED_LOCATION)?;
        let init_last_prefetch = attr(LAST_PREFETCH_LOCATION)?;

        for kind in [SET_PREFERRED_LOCATION, SET_ACCESSED_BY, SET_READ_MOSTLY] {
            self.advise(self.buffer, TEST_BYTES, kind, self.device)?;
        }
        let (mut set_read_mostly, mut set_pref_loc, mut set_accessed_by) =
            (-99i32, -99i32, [-99i32; 4]);
        let mut outputs = [
            argument(&mut set_read_mostly),
            argument(&mut set_pref_loc),
            argument(&mut set_accessed_by),
        ];
        let mut sizes = [size_of::<i32>(), size_of::<i32>(), size_of::<[i32; 4]>()];
        let mut kinds = [READ_MOSTLY, PREFERRED_LOCATION, ACCESSED_BY];
        check(
            "cuMemRangeGetAttributes(attr_ptrs, attr_sizes, attr_ids, 3, d_buf, bytes)",
            unsafe {
                (self.advice.attributes)(
                    outputs.as_mut_ptr(),
                    sizes.as_mut_ptr(),
                    kinds.as_mut_ptr(),
                    outputs.len(),
                    self.buffer,
                    TEST_BYTES,
                )
            },
        )?;

        const HALF: usize = TEST_BYTES / 2;
        let mid = self.buffer + HALF as u64;
        self.advise(mid, HALF, SET_PREFERRED_LOCATION, CPU)?;
        let sub0_pref_loc = self.attribute(PREFERRED_LOCATION, self.buffer, HALF, -99i32)?;
        let sub1_pref_loc = self.attribute(PREFERRED_LOCATION, mid, HALF, -99i32)?;

        for kind in [
            UNSET_READ_MOSTLY,
            UNSET_ACCESSED_BY,
            UNSET_PREFERRED_LOCATION,
        ] {
            self.advise(self.buffer, TEST_BYTES, kind, self.device)?;
        }
        let unset_read_mostly = attr(READ_MOSTLY)?;
        let unset_pref_loc = attr(PREFERRED_LOCATION)?;
        let unset_accessed_by =
            self.attribute(ACCESSED_BY, self.buffer, TEST_BYTES, [-99i32; 4])?;
        let advise_ok = init_read_mostly == 0
            && init_pref_loc == INVALID_DEVICE
            && init_last_prefetch == INVALID_DEVICE
            && set_read_mostly == 1
            && set_pref_loc == self.device
            && set_accessed_by[0] == self.device
            && sub0_pref_loc == self.device
            && sub1_pref_loc == CPU
            && unset_read_mostly == 0
            && unset_pref_loc == INVALID_DEVICE
            && unset_accessed_by[0] == INVALID_DEVICE;

        const PATTERN: u32 = 0x13570000;
        const SALT1: u32 = 0xA5A55A5A;
        const SALT2: u32 = 0x5A5AA5A5;
        const CPU_INCREMENT: u32 = 0x01010101;
        self.initialize(PATTERN);
        self.prefetch(self.device)?;
        let after_gpu_prefetch = attr(LAST_PREFETCH_LOCATION)?;
        self.launch(SALT1)?;
        self.prefetch(CPU)?;
        self.sync()?;
        let after_cpu_prefetch = attr(LAST_PREFETCH_LOCATION)?;
        let after_first = |index, page| ((PATTERN ^ index) ^ SALT1) + page;
        let (pass1_mismatches, pass1_sum, pass1_digest) = self.summary(after_first);

        unsafe {
            word(self.sum).write_volatile(0);
            update_pages(self.buffer, |_, pointer| {
                pointer.read_volatile().wrapping_add(CPU_INCREMENT)
            });
        }
        self.prefetch(self.device)?;
        self.launch(SALT2)?;
        self.prefetch(CPU)?;
        self.sync()?;
        let (pass2_mismatches, pass2_sum, pass2_digest) = self.summary(|index, page| {
            (after_first(index, page).wrapping_add(CPU_INCREMENT) ^ SALT2).wrapping_add(page)
        });
        let prefetch_ok = after_gpu_prefetch == self.device
            && after_cpu_prefetch == CPU
            && pass1_mismatches == 0
            && pass1_sum == EXPECTED_SUM
            && pass2_mismatches == 0
            && pass2_sum == EXPECTED_SUM;

        Ok(FullResults {
            advise_ok,
            prefetch_ok,
            init_read_mostly,
            init_pref_loc,
            init_last_prefetch,
            set_read_mostly,
            set_pref_loc,
            set_accessed_by0: set_accessed_by[0],
            sub0_pref_loc,
            sub1_pref_loc,
            unset_read_mostly,
            unset_pref_loc,
            unset_accessed_by0: unset_accessed_by[0],
            after_gpu_prefetch,
            after_cpu_prefetch,
            pass1_mismatches,
            pass1_sum,
            pass1_digest,
            pass2_mismatches,
            pass2_sum,
            pass2_digest,
        })
    }
}

struct FullResults {
    advise_ok: bool,
    prefetch_ok: bool,
    init_read_mostly: i32,
    init_pref_loc: i32,
    init_last_prefetch: i32,
    set_read_mostly: i32,
    set_pref_loc: i32,
    set_accessed_by0: i32,
    sub0_pref_loc: i32,
    sub1_pref_loc: i32,
    unset_read_mostly: i32,
    unset_pref_loc: i32,
    unset_accessed_by0: i32,
    after_gpu_prefetch: i32,
    after_cpu_prefetch: i32,
    pass1_mismatches: u32,
    pass1_sum: u32,
    pass1_digest: u32,
    pass2_mismatches: u32,
    pass2_sum: u32,
    pass2_digest: u32,
}

impl FullResults {
    fn report(self, rc_teardown: Status) -> bool {
        let passed = self.advise_ok && self.prefetch_ok && rc_teardown == 0;
        println!(
            concat!(
                r#"{{"passed":{},"advise_ok":{},"prefetch_ok":{},"#,
                r#""init_read_mostly":{},"init_pref_loc":{},"init_last_prefetch":{},"#,
                r#""set_read_mostly":{},"set_pref_loc":{},"set_accessed_by0":{},"#,
                r#""sub0_pref_loc":{},"sub1_pref_loc":{},"#,
                r#""unset_read_mostly":{},"unset_pref_loc":{},"unset_accessed_by0":{},"#,
                r#""after_gpu_prefetch":{},"after_cpu_prefetch":{},"#,
                r#""pass1_mismatches":{},"pass1_sum":{},"pass1_digest":"0x{:08x}","#,
                r#""pass2_mismatches":{},"pass2_sum":{},"pass2_digest":"0x{:08x}","rc_teardown":{}}}"#
            ),
            passed,
            self.advise_ok,
            self.prefetch_ok,
            self.init_read_mostly,
            self.init_pref_loc,
            self.init_last_prefetch,
            self.set_read_mostly,
            self.set_pref_loc,
            self.set_accessed_by0,
            self.sub0_pref_loc,
            self.sub1_pref_loc,
            self.unset_read_mostly,
            self.unset_pref_loc,
            self.unset_accessed_by0,
            self.after_gpu_prefetch,
            self.after_cpu_prefetch,
            self.pass1_mismatches,
            self.pass1_sum,
            self.pass1_digest,
            self.pass2_mismatches,
            self.pass2_sum,
            self.pass2_digest,
            rc_teardown
        );
        passed
    }
}

enum Results {
    Full(FullResults),
    Single {
        mismatches: u32,
        sum: u32,
        digest: u32,
    },
}

fn run(cuda: &Cuda, advice: &Advice, bdf: &CStr, mode: Mode) -> Result<bool, Failure> {
    let device = cuda.select_device(bdf)?;
    let mut context = ptr::null_mut();
    check("cuCtxCreate(&ctx, 0, dev)", unsafe {
        (cuda.context_create)(&mut context, 0, device)
    })?;
    let mut stream = ptr::null_mut();
    check("cuStreamCreate(&stream, 0)", unsafe {
        (advice.stream_create)(&mut stream, 0)
    })?;
    let (module, function) = cuda.function(device, PTX_MULTIPAGE_RW, c"multipage_uvm_rw")?;
    let buffer = cuda.alloc(TEST_BYTES)?;
    let sum = cuda.alloc(PAGE_BYTES)?;
    let workload = Workload {
        cuda,
        advice,
        device,
        stream,
        function,
        buffer,
        sum,
    };

    let results = if mode == Mode::Full {
        Results::Full(workload.full()?)
    } else {
        let (mismatches, sum, digest) = workload.single_pass(mode)?;
        Results::Single {
            mismatches,
            sum,
            digest,
        }
    };
    let mut rc_teardown = 0;
    record_teardown(&mut rc_teardown, "cuMemFree(d_sum)", unsafe {
        (cuda.free)(sum)
    });
    record_teardown(
        &mut rc_teardown,
        if mode == Mode::Full {
            "cuMemFree(d_buf)"
        } else {
            "cuMemFree(d_pages)"
        },
        unsafe { (cuda.free)(buffer) },
    );
    record_teardown(&mut rc_teardown, "cuModuleUnload", unsafe {
        (cuda.module_unload)(module)
    });
    record_teardown(&mut rc_teardown, "cuStreamDestroy", unsafe {
        (advice.stream_destroy)(stream)
    });
    record_teardown(&mut rc_teardown, "cuCtxDestroy", unsafe {
        (cuda.context_destroy)(context)
    });
    match results {
        Results::Full(full) => Ok(full.report(rc_teardown)),
        Results::Single {
            mismatches,
            sum,
            digest,
        } => {
            let passed = mismatches == 0 && sum == EXPECTED_SUM && rc_teardown == 0;
            println!(
                r#"{{"passed":{},"mode":"{}","mismatches":{},"sum":{},"digest":"0x{:08x}","rc_teardown":{}}}"#,
                passed,
                mode.name(),
                mismatches,
                sum,
                digest,
                rc_teardown
            );
            Ok(passed)
        }
    }
}

fn main() -> ExitCode {
    let (bdf, mode) = match arguments() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    run_uvm_probe(Advice::load, |cuda, advice| run(cuda, advice, &bdf, mode))
}
