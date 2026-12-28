#!/usr/bin/env python3
"""Offline regression tests for IPC/multi-process child helpers in tools/cuda_parity_suite.rs."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

if __package__:
    from .cuda_probe_fixture import build_stub_probe
else:
    from cuda_probe_fixture import build_stub_probe

ROOT = Path(__file__).resolve().parents[2]
SUITE = ROOT / "tools" / "cuda_parity_suite.rs"

HARNESS_C = r"""
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include <fcntl.h>

typedef int CUresult;
typedef int CUdevice;
typedef void *CUcontext;
typedef void *CUevent;
typedef uint64_t CUdeviceptr;
ssize_t __real_read(int, void *, size_t);
ssize_t __real_write(int, const void *, size_t);
pid_t __real_waitpid(pid_t, int *, int);
int inherited_reader = -1, inherited_writer = -1;

typedef struct { unsigned char reserved[64]; } TestIpcMemHandle;
typedef struct { unsigned char reserved[64]; } TestIpcEventHandle;

uint32_t g_ipc_mem_buf[1024];
static uint32_t g_ind_mem_buf[1024];
int g_ctx_creates = 0;
int g_ctx_destroys = 0;
int g_ev_opens = 0;
int g_ev_destroys = 0;
int g_ipc_opens = 0;
int g_ipc_closes = 0;
int g_mem_allocs = 0;
int g_mem_frees = 0;
int g_dlcloses = 0;

const char *g_missing_sym = NULL;
int g_fail_ipc_open = 0;
int g_fail_ipc_ev_sync = 0;
int g_fail_ipc_close = 0;
int g_fail_ev_destroy = 0;
int g_fail_ctx_destroy = 0;
int g_fail_mem_free = 0;
int g_fail_memset = 0;

void reset_state(void) {
    memset(g_ipc_mem_buf, 0, sizeof(g_ipc_mem_buf));
    g_ipc_mem_buf[0] = 0x42420000u;
    memset(g_ind_mem_buf, 0, sizeof(g_ind_mem_buf));
    g_ctx_creates = g_ctx_destroys = 0;
    g_ev_opens = g_ev_destroys = 0;
    g_ipc_opens = g_ipc_closes = 0;
    g_mem_allocs = g_mem_frees = 0;
    g_dlcloses = 0;
    g_missing_sym = NULL;
    g_fail_ipc_open = g_fail_ipc_ev_sync = g_fail_ipc_close = 0;
    g_fail_ev_destroy = g_fail_ctx_destroy = g_fail_mem_free = g_fail_memset = 0;
}

static CUresult stub_cuInit(unsigned int flags) {
    (void)flags;
    if (inherited_reader >= 0 && fcntl(inherited_reader, F_GETFD) != -1) return 1;
    if (inherited_writer >= 0 && fcntl(inherited_writer, F_GETFD) != -1) return 1;
    return 0;
}
static CUresult stub_cuDeviceGet(CUdevice *d, int ord) { *d = ord; return 0; }
static CUresult stub_cuDeviceGetByPCIBusId(CUdevice *d, const char *bdf) { (void)bdf; *d = 0; return 0; }
static CUresult stub_cuCtxCreate_v2(CUcontext *c, unsigned int f, CUdevice d) {
    (void)f; (void)d;
    g_ctx_creates++;
    *c = (CUcontext)(uintptr_t)0x100;
    return 0;
}
static CUresult stub_cuCtxDestroy_v2(CUcontext c) {
    (void)c;
    g_ctx_destroys++;
    return g_fail_ctx_destroy;
}
static CUresult stub_cuIpcOpenMemHandle_v2(CUdeviceptr *p, TestIpcMemHandle h, unsigned int f) {
    (void)h; (void)f;
    if (g_fail_ipc_open) return g_fail_ipc_open;
    g_ipc_opens++;
    *p = (CUdeviceptr)(uintptr_t)g_ipc_mem_buf;
    return 0;
}
static CUresult stub_cuIpcCloseMemHandle(CUdeviceptr p) {
    (void)p;
    g_ipc_closes++;
    return g_fail_ipc_close;
}
static CUresult stub_cuIpcOpenEventHandle(CUevent *e, TestIpcEventHandle h) {
    (void)h;
    g_ev_opens++;
    *e = (CUevent)(uintptr_t)0x200;
    return 0;
}
static CUresult stub_cuEventSynchronize(CUevent e) {
    (void)e;
    return g_fail_ipc_ev_sync;
}
static CUresult stub_cuEventDestroy_v2(CUevent e) {
    (void)e;
    g_ev_destroys++;
    return g_fail_ev_destroy;
}
static CUresult stub_cuMemAlloc_v2(CUdeviceptr *p, size_t sz) {
    (void)sz;
    g_mem_allocs++;
    *p = (CUdeviceptr)(uintptr_t)g_ind_mem_buf;
    return 0;
}
static CUresult stub_cuMemFree_v2(CUdeviceptr p) {
    (void)p;
    g_mem_frees++;
    return g_fail_mem_free;
}
static CUresult stub_cuMemsetD32_v2(CUdeviceptr p, unsigned int v, size_t n) {
    if (g_fail_memset) return g_fail_memset;
    uint32_t *dst = (uint32_t *)(uintptr_t)p;
    for (size_t i = 0; i < n; i++) dst[i] = v;
    return 0;
}
static CUresult stub_cuMemcpyDtoH_v2(void *dst, CUdeviceptr src, size_t bytes) {
    memcpy(dst, (const void *)(uintptr_t)src, bytes);
    return 0;
}
static CUresult stub_cuCtxSynchronize(void) { return 0; }

void *__wrap_dlopen(const char *path, int flags) {
    (void)path; (void)flags;
    return (void *)(uintptr_t)0x1;
}
int __wrap_dlclose(void *handle) {
    (void)handle;
    g_dlcloses++;
    return 0;
}
void *__wrap_dlsym(void *handle, const char *sym) {
    (void)handle;
    if (g_missing_sym && strcmp(g_missing_sym, sym) == 0) return NULL;
    if (strcmp(sym, "cuInit") == 0) return (void *)stub_cuInit;
    if (strcmp(sym, "cuDeviceGet") == 0) return (void *)stub_cuDeviceGet;
    if (strcmp(sym, "cuDeviceGetByPCIBusId") == 0) return (void *)stub_cuDeviceGetByPCIBusId;
    if (strcmp(sym, "cuCtxCreate_v2") == 0) return (void *)stub_cuCtxCreate_v2;
    if (strcmp(sym, "cuCtxDestroy_v2") == 0) return (void *)stub_cuCtxDestroy_v2;
    if (strcmp(sym, "cuIpcOpenMemHandle_v2") == 0) return (void *)stub_cuIpcOpenMemHandle_v2;
    if (strcmp(sym, "cuIpcCloseMemHandle") == 0) return (void *)stub_cuIpcCloseMemHandle;
    if (strcmp(sym, "cuIpcOpenEventHandle") == 0) return (void *)stub_cuIpcOpenEventHandle;
    if (strcmp(sym, "cuEventSynchronize") == 0) return (void *)stub_cuEventSynchronize;
    if (strcmp(sym, "cuEventDestroy_v2") == 0) return (void *)stub_cuEventDestroy_v2;
    if (strcmp(sym, "cuMemAlloc_v2") == 0) return (void *)stub_cuMemAlloc_v2;
    if (strcmp(sym, "cuMemFree_v2") == 0) return (void *)stub_cuMemFree_v2;
    if (strcmp(sym, "cuMemsetD32_v2") == 0) return (void *)stub_cuMemsetD32_v2;
    if (strcmp(sym, "cuMemcpyDtoH_v2") == 0) return (void *)stub_cuMemcpyDtoH_v2;
    if (strcmp(sym, "cuCtxSynchronize") == 0) return (void *)stub_cuCtxSynchronize;
    return NULL;
}

int g_read_eintr_left = 0;
int g_write_eintr_left = 0;
int g_waitpid_eintr_left = 0;
size_t g_read_max_chunk = 0;
size_t g_write_max_chunk = 0;
int g_read_force_err = 0;
int g_write_force_err = 0;
int g_read_calls = 0;
int g_write_calls = 0;
int g_waitpid_calls = 0;

void reset_io_mocks(void) {
    g_read_eintr_left = g_write_eintr_left = g_waitpid_eintr_left = 0;
    g_read_max_chunk = g_write_max_chunk = 0;
    g_read_force_err = g_write_force_err = 0;
    g_read_calls = g_write_calls = g_waitpid_calls = 0;
}

ssize_t __wrap_read(int fd, void *buf, size_t count) {
    g_read_calls++;
    if (g_read_eintr_left > 0) {
        g_read_eintr_left--;
        errno = EINTR;
        return -1;
    }
    if (g_read_force_err) {
        errno = g_read_force_err;
        return -1;
    }
    if (g_read_max_chunk && count > g_read_max_chunk) count = g_read_max_chunk;
    return __real_read(fd, buf, count);
}

ssize_t __wrap_write(int fd, const void *buf, size_t count) {
    if (fd <= 2) return __real_write(fd, buf, count);
    g_write_calls++;
    if (g_write_eintr_left > 0) {
        g_write_eintr_left--;
        errno = EINTR;
        return -1;
    }
    if (g_write_force_err) {
        errno = g_write_force_err;
        return -1;
    }
    if (g_write_max_chunk && count > g_write_max_chunk) count = g_write_max_chunk;
    return __real_write(fd, buf, count);
}

pid_t __wrap_waitpid(pid_t pid, int *status, int options) {
    g_waitpid_calls++;
    if (g_waitpid_eintr_left > 0) {
        g_waitpid_eintr_left--;
        errno = EINTR;
        return -1;
    }
    return __real_waitpid(pid, status, options);
}

"""

# Exercise the real Rust lifecycle, IPC peer and wait helpers in a single-threaded
# process. Only the CUDA symbol provider and injected syscall failures are mocked.
HARNESS_RS = r"""
unsafe extern "C" {
    fn reset_state();
    fn reset_io_mocks();
    static mut inherited_reader: c_int;
    static mut inherited_writer: c_int;
    static mut g_ipc_mem_buf: [u32; 1024];
    static mut g_dlcloses: c_int;
    static mut g_ipc_closes: c_int;
    static mut g_ev_destroys: c_int;
    static mut g_ctx_destroys: c_int;
    static mut g_mem_frees: c_int;
    static mut g_missing_sym: *const c_char;
    static mut g_fail_ipc_open: c_int;
    static mut g_fail_ipc_ev_sync: c_int;
    static mut g_fail_ipc_close: c_int;
    static mut g_fail_ev_destroy: c_int;
    static mut g_fail_ctx_destroy: c_int;
    static mut g_fail_mem_free: c_int;
    static mut g_fail_memset: c_int;
    static mut g_read_eintr_left: c_int;
    static mut g_write_eintr_left: c_int;
    static mut g_waitpid_eintr_left: c_int;
    static mut g_read_max_chunk: usize;
    static mut g_write_max_chunk: usize;
    static mut g_read_force_err: c_int;
    static mut g_write_force_err: c_int;
    static mut g_read_calls: c_int;
    static mut g_write_calls: c_int;
    static mut g_waitpid_calls: c_int;
}

unsafe fn test_cuda_children() {
    let selector = c"dev:0".as_ptr();
    let ipc = || run_ipc_child_cuda(selector, &[0x5a; 128]);
    let independent = || run_independent_cuda_child(selector);
    reset_state();
    assert_eq!(ipc(), 0);
    assert_eq!({g_ipc_mem_buf[0]}, 0xbeef_7777);
    assert_eq!((g_ipc_closes, g_ev_destroys, g_ctx_destroys, g_dlcloses), (1, 1, 1, 1));

    reset_state();
    g_fail_ipc_open = 700;
    assert_eq!(ipc(), 1);
    assert_eq!((g_ipc_closes, g_ev_destroys, g_ctx_destroys), (0, 1, 1));
    for missing in [c"cuMemcpyDtoH_v2", c"cuMemsetD32_v2", c"cuCtxSynchronize",
                    c"cuIpcCloseMemHandle", c"cuEventDestroy_v2", c"cuCtxDestroy_v2"] {
        reset_state();
        g_missing_sym = missing.as_ptr();
        assert_eq!(ipc(), 1, "{missing:?}");
        assert_eq!({g_dlcloses}, 1);
    }
    for fail in 0..4 {
        reset_state();
        match fail {
            0 => g_fail_ipc_close = 700,
            1 => g_fail_ev_destroy = 700,
            2 => g_fail_ctx_destroy = 700,
            _ => g_fail_ipc_ev_sync = 600,
        }
        assert_eq!(ipc(), if fail == 3 {2} else {1});
        assert_eq!((g_ipc_closes, g_ev_destroys, g_ctx_destroys), (1, 1, 1));
    }
    for expected in [0, 15, 18, 19] {
        reset_state();
        match expected {
            15 => g_fail_memset = 700,
            18 => g_fail_mem_free = 700,
            19 => g_fail_ctx_destroy = 700,
            _ => {}
        }
        assert_eq!(independent(), expected);
        assert_eq!((g_mem_frees, g_ctx_destroys, g_dlcloses), (1, 1, 1));
    }
}

unsafe fn test_pipes_and_wait() {
    let (mut reader, mut writer) = io::pipe().unwrap();
    let sent: [u8; 128] = std::array::from_fn(|i| i as u8);
    let mut received = [0; 128];
    reset_io_mocks();
    g_write_eintr_left = 2;
    g_write_max_chunk = 17;
    writer.write_all(&sent).unwrap();
    assert_eq!({g_write_calls}, 10);
    g_read_eintr_left = 2;
    g_read_max_chunk = 13;
    reader.read_exact(&mut received).unwrap();
    assert_eq!({g_read_calls}, 12);
    assert_eq!(sent, received);

    reset_io_mocks();
    g_write_force_err = 5; // EIO
    assert!(writer.write_all(&sent).is_err());
    assert_eq!({g_write_calls}, 1);
    g_read_force_err = 5;
    assert!(reader.read_exact(&mut received).is_err());
    assert_eq!({g_read_calls}, 1);
    reset_io_mocks();
    drop(writer);
    assert_eq!(reader.read_exact(&mut received).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    drop(reader);

    g_waitpid_eintr_left = 2;
    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 { _exit(42); }
    assert_eq!(wait_child(pid), Some(42));
    assert_eq!({g_waitpid_calls}, 3);
}

unsafe fn test_forked_peers() {
    let selector = c"dev:0".as_ptr();
    for send_handles in [false, true] {
        reset_state();
        reset_io_mocks();
        let mut peer = start_ipc_peer(selector).unwrap();
        // cuInit will fail if the independent process inherited either parent pipe end.
        inherited_reader = peer.receive.as_raw_fd();
        inherited_writer = peer.send.as_raw_fd();
        assert!(independent_cuda_process(selector, Some(&peer)));
        inherited_reader = -1;
        inherited_writer = -1;
        if send_handles {
            peer.send.write_all(&[0x5a; 128]).unwrap();
        }
        drop(peer.send);
        let mut reply = [99];
        peer.receive.read_exact(&mut reply).unwrap();
        assert_eq!(reply[0], u8::from(!send_handles));
        assert_eq!(wait_child(peer.pid), Some(reply[0]));
    }
}

fn main() {
    unsafe {
        test_cuda_children();
        test_pipes_and_wait();
        test_forked_peers();
    }
    println!("ALL_OK");
}
"""


@unittest.skipUnless(shutil.which("cc"), "needs a C compiler")
class CudaParitySuiteIpcChildTests(unittest.TestCase):
    def test_suite_compiles_without_warnings(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nvdriver-parity-shadow-") as tmp:
            out = Path(tmp) / "cuda_parity_suite"
            res = subprocess.run(
                [os.environ.get("RUSTC", "rustc"), "--edition=2024", "-Dwarnings",
                 str(SUITE), "-o", str(out)],
                capture_output=True,
                text=True,
                check=False,
                timeout=60,
            )
            self.assertEqual(res.returncode, 0, res.stderr)

    def test_ipc_and_independent_child_helpers(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nvdriver-parity-ipc-") as tmp:
            src = Path(tmp) / "harness.rs"
            (Path(tmp) / "cuda_ptx_target.rs").symlink_to(SUITE.with_name("cuda_ptx_target.rs"))
            source = SUITE.read_text().replace("fn main()", "#[allow(dead_code)] fn suite_main()", 1)
            src.write_text(source + HARNESS_RS, encoding="utf-8")
            exe = build_stub_probe(
                src, HARNESS_C, Path(tmp),
                wrap=("dlclose", "dlsym", "read", "write", "waitpid"),
            )
            run = subprocess.run(
                [str(exe)],
                capture_output=True,
                text=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertEqual(run.stdout.strip(), "ALL_OK")


if __name__ == "__main__":
    unittest.main()
