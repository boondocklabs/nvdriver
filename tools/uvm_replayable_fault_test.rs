// SPDX-License-Identifier: MIT
//! GV100 multipage replayable-fault and shared-memory atomic parity probe.
//! Build: rustc --edition=2024 -O tools/uvm_replayable_fault_test.rs -o target/hardware-hello/uvm-replayable-fault-test
//! Run: target/hardware-hello/uvm-replayable-fault-test [pci-bdf]

mod cuda_uvm_probe;

use cuda_uvm_probe::*;
use std::{
    env,
    ffi::{CStr, CString},
    os::unix::ffi::OsStrExt,
    process::ExitCode,
    ptr,
};
const PTX_MULTIPAGE_FAULT: &CStr = c".version 6.0
.target sm_70
.address_size 64
.visible .entry multipage_uvm_rw(
    .param .u64 base_ptr,
    .param .u64 sum_ptr
) {
    .reg .u32 %r<8>;
    .reg .u64 %rd<6>;
    .reg .pred %p<2>;
    ld.param.u64 %rd1, [base_ptr];
    ld.param.u64 %rd2, [sum_ptr];
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %tid.x;
    shl.b32 %r3, %r1, 10;
    add.u32 %r3, %r3, %r2;
    mul.wide.u32 %rd3, %r3, 4;
    add.u64 %rd4, %rd1, %rd3;
    ld.global.u32 %r4, [%rd4];
    xor.b32 %r5, %r4, 0xA5A55A5A;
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
const PTX_SHMEM_ATOMIC: &CStr = c".version 6.0
.target sm_70
.address_size 64
.visible .entry shmem_atomic_sum(
    .param .u64 out_ptr,
    .param .u32 scale
) {
    .shared .align 4 .u32 sdata[256];
    .reg .u32 %r<12>;
    .reg .u64 %rd<6>;
    .reg .pred %p<4>;
    ld.param.u64 %rd1, [out_ptr];
    ld.param.u32 %r1, [scale];
    mov.u32 %r2, %tid.x;
    mov.u32 %r3, %ctaid.x;
    add.u32 %r4, %r2, %r3;
    add.u32 %r4, %r4, %r1;
    mul.wide.u32 %rd2, %r2, 4;
    mov.u64 %rd3, sdata;
    add.u64 %rd3, %rd3, %rd2;
    st.shared.u32 [%rd3], %r4;
    bar.sync 0;
    setp.ne.u32 %p1, %r2, 0;
    @%p1 bra DONE;
    mov.u32 %r5, 0;
    mov.u32 %r6, 0;
LOOP:
    mul.wide.u32 %rd4, %r6, 4;
    mov.u64 %rd5, sdata;
    add.u64 %rd5, %rd5, %rd4;
    ld.shared.u32 %r7, [%rd5];
    add.u32 %r5, %r5, %r7;
    add.u32 %r6, %r6, 1;
    setp.lt.u32 %p2, %r6, 256;
    @%p2 bra LOOP;
    atom.global.add.u32 %r8, [%rd1], %r5;
    add.u32 %r9, %r3, 1;
    mul.wide.u32 %rd4, %r9, 4;
    add.u64 %rd4, %rd1, %rd4;
    st.global.u32 [%rd4], %r5;
DONE:
    ret;
}
";

fn run(cuda: &Cuda, replay: &Replay, bdf: &CStr) -> Result<bool, Failure> {
    let device = cuda.select_device(bdf)?;
    let mut context = ptr::null_mut();
    check("cuCtxCreate(&ctx, 0, dev)", unsafe {
        (cuda.context_create)(&mut context, 0, device)
    })?;

    let mut pages = cuda.alloc(TEST_BYTES)?;
    let mut sum = cuda.alloc(PAGE_BYTES)?;
    unsafe {
        word(sum).write_volatile(0);
        update_pages(pages, |index, _| 0x13570000 ^ index as u32);
    }
    let (module, function) = cuda.function(device, PTX_MULTIPAGE_FAULT, c"multipage_uvm_rw")?;
    cuda.launch_pages(
        function,
        ptr::null_mut(),
        &mut [argument(&mut pages), argument(&mut sum)],
    )?;
    check("cuCtxSynchronize()", unsafe { (replay.context_sync)() })?;
    let mut rc_teardown = 0;
    record_teardown(&mut rc_teardown, "cuModuleUnload(mod1)", unsafe {
        (cuda.module_unload)(module)
    });
    let (mismatches, digest) = unsafe {
        verify_pages(pages, |index, page| {
            ((0x13570000 ^ index) ^ 0xA5A55A5A) + page
        })
    };
    let block_sum = unsafe { word(sum).read_volatile() };
    let multipage_ok = mismatches == 0 && block_sum == EXPECTED_SUM;
    record_teardown(&mut rc_teardown, "cuMemFree(d_sum)", unsafe {
        (cuda.free)(sum)
    });
    record_teardown(&mut rc_teardown, "cuMemFree(d_pages)", unsafe {
        (cuda.free)(pages)
    });

    let (shmem_ok, shmem_total, managed_digest) = if rc_teardown == 0 {
        const SHMEM_BYTES: usize = 65536;
        let mut managed = cuda.alloc(SHMEM_BYTES)?;
        unsafe { word(managed).cast::<u8>().write_bytes(0, SHMEM_BYTES) };
        let (module, function) = cuda.function(device, PTX_SHMEM_ATOMIC, c"shmem_atomic_sum")?;
        let mut scale = 7u32;
        cuda.launch_pages(
            function,
            ptr::null_mut(),
            &mut [argument(&mut managed), argument(&mut scale)],
        )?;
        check("cuCtxSynchronize()", unsafe { (replay.context_sync)() })?;
        record_teardown(&mut rc_teardown, "cuModuleUnload(mod2)", unsafe {
            (cuda.module_unload)(module)
        });

        let output = word(managed);
        let managed_digest = (0..=PAGE_COUNT).fold(2166136261, |digest, index| {
            digest_word(digest, unsafe { output.add(index).read_volatile() })
        });
        let shmem_total = unsafe { output.read_volatile() };
        let shmem_ok = shmem_total == 2719744 && managed_digest == 0x5050221f;
        record_teardown(&mut rc_teardown, "cuMemFree(d_uvm)", unsafe {
            (cuda.free)(managed)
        });
        (shmem_ok, shmem_total, managed_digest)
    } else {
        (false, 0, 2166136261)
    };
    record_teardown(&mut rc_teardown, "cuCtxDestroy", unsafe {
        (cuda.context_destroy)(context)
    });

    let passed = multipage_ok && shmem_ok && rc_teardown == 0;
    println!(
        concat!(
            r#"{{"passed":{},"multipage_ok":{},"multipage_pages":{},"multipage_mismatches":{},"#,
            r#""block_sum":{},"multipage_digest":"0x{:08x}","#,
            r#""shmem_ok":{},"shmem_total":{},"uvm_managed_digest":"0x{:08x}","rc_teardown":{}}}"#
        ),
        passed,
        multipage_ok,
        PAGE_COUNT,
        mismatches,
        block_sum,
        digest,
        shmem_ok,
        shmem_total,
        managed_digest,
        rc_teardown
    );
    Ok(passed)
}

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let requested = args.next();
    let empty = requested.as_ref().is_some_and(|arg| arg.is_empty());
    let bdf = requested.unwrap_or_default();
    if empty || args.next().is_some() || bdf.as_bytes().starts_with(b"-") {
        eprintln!("usage: {} [pci-bdf]", program.to_string_lossy());
        return ExitCode::from(2);
    }
    let bdf = CString::new(bdf.as_bytes()).expect("arguments cannot contain null bytes");
    run_uvm_probe(Replay::load, |cuda, replay| run(cuda, replay, &bdf))
}
