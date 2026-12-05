#!/usr/bin/env python3
"""Exercise native NV_ESC_EXPORT_TO_DMABUF_FD with owned RM video-memory handles."""

import ctypes
import errno
import fcntl
import mmap
import os
import struct
from contextlib import ExitStack

BLOCK = 2 * 1024 * 1024
SIZE = 2 * BLOCK


def ioctl(fd, command, buffer):
    fcntl.ioctl(fd, 0xC0004600 | (len(buffer) << 16) | command, buffer)


def alloc(fd, root, parent, handle, cls, params=None):
    address = ctypes.addressof(params) if params is not None else 0
    size = ctypes.sizeof(params) if params is not None else 0
    buf = bytearray(struct.pack("=IIIIQII", root, parent, handle, cls, address, size, 0))
    ioctl(fd, 0x2B, buf)
    status = struct.unpack_from("=I", buf, 28)[0]
    assert status == 0, f"RM_ALLOC class 0x{cls:x} returned 0x{status:x}"
    return struct.unpack_from("=I", buf, 8)[0]


def rm_free(fd, root, parent, handle):
    buf = bytearray(struct.pack("=IIII", root, parent, handle, 0))
    ioctl(fd, 0x29, buf)
    status = struct.unpack_from("=I", buf, 12)[0]
    assert status == 0, f"RM_FREE handle 0x{handle:x} returned 0x{status:x}"


def export(fd, client, handle, *, dmabuf=-1, index=0):
    buf = bytearray(2608)
    struct.pack_into("=iIIII", buf, 0, dmabuf, client, 2, 1, index)
    struct.pack_into("=QBB", buf, 24, SIZE, 0, 1)
    struct.pack_into("=I", buf, 36, handle)
    struct.pack_into("=Q", buf, 1576, BLOCK)
    ioctl(fd, 0xD9, buf)
    return struct.unpack_from("=i", buf)[0], struct.unpack_from("=I", buf, 2600)[0]


def main():
    with ExitStack() as stack:
        for path in ("/dev/nvidia-rs-rmapi-gpu0", "/dev/nvidia-rs-rmapi-ctl"):
            fd = os.open(path, os.O_RDWR | os.O_CLOEXEC)
            stack.callback(os.close, fd)
        ctl = fd
        client = alloc(ctl, 0, 0, 0, 0x41)
        dev_params = ctypes.create_string_buffer(56)
        struct.pack_into("=I", dev_params, 4, client)
        device = alloc(ctl, client, client, 0x80000001, 0x80, dev_params)
        alloc(ctl, client, device, 0x20800001, 0x2080, ctypes.c_uint32(0))
        vid_params = ctypes.create_string_buffer(128)
        struct.pack_into("=I", vid_params, 0, client)
        struct.pack_into("=I", vid_params, 8, 0x1C101)
        struct.pack_into("=I", vid_params, 24, 0x18000000)
        struct.pack_into("=QQ", vid_params, 64, BLOCK, BLOCK)
        first = alloc(ctl, client, device, 0x40000001, 0x40, vid_params)
        second = alloc(ctl, client, device, 0x40000002, 0x40, vid_params)

        dmabuf, status = export(ctl, client, first)
        assert dmabuf >= 0 and status == 0, f"create: fd={dmabuf}, status=0x{status:x}"
        stack.callback(os.close, dmabuf)
        assert os.lseek(dmabuf, 0, os.SEEK_END) == SIZE
        try:
            with mmap.mmap(dmabuf, BLOCK, mmap.MAP_SHARED, mmap.PROT_READ):
                raise AssertionError("mmap accepted a partial VRAM export")
        except OSError as exc:
            if exc.errno != errno.EINVAL:
                raise

        out, status = export(ctl, client, second, dmabuf=dmabuf, index=1)
        assert out == dmabuf and status == 0, f"append: fd={out}, status=0x{status:x}"
        _, status = export(ctl, client, second, dmabuf=dmabuf, index=1)
        assert status == 0x1F, f"repeated append returned 0x{status:x}"

        mapped = stack.enter_context(mmap.mmap(dmabuf, SIZE, mmap.MAP_SHARED,
                                               mmap.PROT_READ | mmap.PROT_WRITE))
        mapped[:4] = b"ABCD"
        mapped[BLOCK:BLOCK + 4] = b"WXYZ"
        rm_free(ctl, client, device, first)
        rm_free(ctl, client, device, second)
        assert mapped[:4] == b"ABCD"
        assert mapped[BLOCK:BLOCK + 4] == b"WXYZ"
        print("NV_RS_RM_VRAM_DMABUF_OK 2 objects, 4 MiB, append and retained backing")


if __name__ == "__main__":
    main()
