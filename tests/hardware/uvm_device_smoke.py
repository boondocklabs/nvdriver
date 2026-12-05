#!/usr/bin/env python3
"""Exercise the live UVM file operations in a disposable guest."""
import errno
import fcntl
import mmap
import os
import struct
from contextlib import contextmanager

UVM_INITIALIZE = 0x30000001
UVM_DEINITIALIZE = 0x30000002
UVM_MM_INITIALIZE = 0x4B
UVM_INIT_MULTI_PROCESS_SHARING = 2
NV_WARN_NOTHING_TO_DO = 0x10006


@contextmanager
def uvm_file():
    fd = os.open("/dev/nvidia-rs-uvm", os.O_RDWR | os.O_CLOEXEC)
    try:
        yield fd
    finally:
        os.close(fd)


def expect_errno(expected, call, *args, **kwargs):
    try:
        call(*args, **kwargs)
    except OSError as exc:
        if exc.errno == expected:
            return
        raise
    raise RuntimeError(f"{call.__name__} unexpectedly succeeded, expected errno {expected}")


def main():
    with uvm_file() as target, uvm_file() as caller:
        expect_errno(errno.ENOSYS, fcntl.ioctl, target, 0xFFFFFFFF, 0)
        expect_errno(errno.EFAULT, fcntl.ioctl, target, UVM_INITIALIZE, 0)
        init = bytearray(struct.pack("=QII", UVM_INIT_MULTI_PROCESS_SHARING, 0xFFFFFFFF, 0))
        if fcntl.ioctl(target, UVM_INITIALIZE, init) != 0 or struct.unpack_from("=I", init, 8)[0] != 0:
            raise RuntimeError("UVM_INITIALIZE failed")

        mm = bytearray(struct.pack("=iI", target, 0xFFFFFFFF))
        if (
            fcntl.ioctl(caller, UVM_MM_INITIALIZE, mm) != 0
            or struct.unpack_from("=I", mm, 4)[0] != NV_WARN_NOTHING_TO_DO
        ):
            raise RuntimeError("cross-file UVM_MM_INITIALIZE failed")

        expect_errno(
            errno.EINVAL, mmap.mmap, target, mmap.PAGESIZE,
            flags=mmap.MAP_PRIVATE, prot=mmap.PROT_READ,
        )
        if fcntl.ioctl(target, UVM_DEINITIALIZE, 0) != 0:
            raise RuntimeError("UVM_DEINITIALIZE failed")
    print("UVM_DEVICE_SMOKE_OK")


if __name__ == "__main__":
    main()
