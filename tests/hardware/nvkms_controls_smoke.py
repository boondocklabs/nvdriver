#!/usr/bin/env python3
"""Exercise the standalone NVKMS 580 control ioctl after loading nvidia_rs_modeset."""

import ctypes
import errno
import fcntl
import os
import struct

IOCTL = 0xC0106D00


def invoke(fd, cmd, size, address):
    fcntl.ioctl(fd, IOCTL, struct.pack("=IIQ", cmd, size, address))


def ioctl(fd, cmd, payload):
    storage = (ctypes.c_char * len(payload)).from_buffer(payload)
    invoke(fd, cmd, len(payload), ctypes.addressof(storage))


def payload(size, *words):
    buf = bytearray(size)
    struct.pack_into(f"={len(words)}I", buf, 0, *words)
    return buf


def check_errno(expected, fn, *args):
    try:
        fn(*args)
    except OSError as exc:
        if exc.errno == expected:
            return
        raise AssertionError(f"command {args[1]}: expected errno {expected}, got {exc.errno}") from exc
    raise AssertionError(f"command {args[1]}: expected errno {expected}, ioctl succeeded")


def main():
    fd = os.open("/dev/nvidia-rs-modeset", os.O_RDWR | os.O_CLOEXEC)
    other_fd = os.open("/dev/null", os.O_RDWR | os.O_CLOEXEC)
    try:
        device_params = bytearray(1512)
        device_params[:10] = b"580.178.04"
        struct.pack_into("=I", device_params, 624, 0xFFFFFFFF)
        ioctl(fd, 0, device_params)
        status, device, gpu_mask = struct.unpack_from("=III", device_params, 624)
        assert status == 0 and device != 0 and gpu_mask == 1
        closed_fd = 0x7FFFFFFF
        cases = [
            (errno.EINVAL, 10, payload(52, device, 1, 0)),  # Headless cursor update.
            (errno.EINVAL, 29, payload(24, 1)),  # No framelock boards.
            (errno.EINVAL, 34, payload(8, 0xFFFFFFFF)),  # Negative FD.
            (errno.EBADF, 34, payload(8, closed_fd)),
            (errno.EINVAL, 34, payload(8, other_fd)),  # Wrong file type.
            (errno.EINVAL, 34, payload(8, fd)),  # A client is not a unicast event descriptor.
            (errno.EINVAL, 40, payload(144, closed_fd, device, 4)),  # Invalid permission.
            (errno.EBADF, 40, payload(144, closed_fd, device, 2)),
            (errno.EINVAL, 40, payload(144, other_fd, device, 2)),  # Wrong file type.
            (errno.EBADF, 41, payload(140, closed_fd, device)),
            (errno.EINVAL, 44, payload(12, device, 0)),  # Invalid surface.
            (errno.EOPNOTSUPP, 44, payload(12, device, 1)),
            (errno.EINVAL, 48, payload(2568, device, 1)),  # Unknown group.
            (errno.EINVAL, 63, payload(12, device)),  # Incorrect wire size.
            (errno.EOPNOTSUPP, 63, payload(16, device)),
            (errno.EINVAL, 66, payload(8, device)),  # Unknown command.
        ]
        for expected, cmd, buf in cases:
            check_errno(expected, ioctl, fd, cmd, buf)
        check_errno(errno.EFAULT, invoke, fd, 10, 52, 1)

        ioctl(fd, 1, payload(8, device))
        check_errno(errno.EINVAL, ioctl, fd, 63, payload(16, device))
        print(f"NV_RS_NVKMS_CONTROLS_OK {len(cases) + 2} checks")
    finally:
        os.close(other_fd)
        os.close(fd)


if __name__ == "__main__":
    main()
