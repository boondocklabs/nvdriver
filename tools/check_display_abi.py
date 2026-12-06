#!/usr/bin/env python3
"""Measure NVIDIA modeset bridge and DRM ioctl layouts from their ABI headers."""
import argparse
import json
import os
from pathlib import Path

from rust_abi_probe import run_probe

ROOT = Path(__file__).resolve().parents[1]
DRM_HEADER = Path("nvidia-drm/nvidia-drm-ioctl.h")
GPU_INFO_FIELDS = ("pci_info", "needs_numa_setup", "os_device_ptr")
SIZES = (
    ("nvidia_modeset_callbacks_t", "nvidia_modeset_callbacks_t", 32),
    ("nvidia_modeset_rm_ops_t", "nvidia_modeset_rm_ops_t", 72),
    ("import_nvkms", "drm_nvidia_gem_import_nvkms_memory_params", 32),
    ("export_nvkms", "drm_nvidia_gem_export_nvkms_memory_params", 24),
    ("alloc_nvkms", "drm_nvidia_gem_alloc_nvkms_memory_params", 24),
    ("export_dmabuf", "drm_nvidia_gem_export_dmabuf_memory_params", 24),
    ("identify", "drm_nvidia_gem_identify_object_params", 8),
    ("get_dev_info", "drm_nvidia_get_dev_info_params", 36),
    ("prime_fence_ctx", "drm_nvidia_prime_fence_context_create_params", 48),
)


def resolve_header():
    candidates = []
    if source := os.environ.get("NV_RS_KERNEL_SRC"):
        candidates.append(Path(source))
    if analysis := os.environ.get("NV_RS_ANALYSIS_ROOT"):
        candidates.extend(
            Path(analysis) / path for path in (
                "extracted/kernel",
                "reference/open-gpu-kernel-modules-580.178.04/kernel-open",
            )
        )
    candidates.extend(Path("/usr/src") / name for name in (
        "nvidia-srv-580.178.04", "nvidia-580.178.04",
    ))
    for candidate in candidates:
        header = candidate / DRM_HEADER
        if header.is_file():
            return header
    raise FileNotFoundError("Cannot locate the NVIDIA 580.178.04 DRM ioctl header. "
                            "Set NV_RS_KERNEL_SRC or pass --header.")


def layout_probe(header):
    gpu_info_offsets = ", ".join(f"offset_of!(nv_gpu_info_t, {field})"
                                 for field in GPU_INFO_FIELDS)
    program = [
        "use std::mem::{offset_of, size_of};",
        "",
        "fn main() {",
        '    println!("nv_gpu_info_t={}:{},{},{}", '
        f'size_of::<nv_gpu_info_t>(), {gpu_info_offsets});',
    ]
    program.extend(f'    println!("{label}={{}}", size_of::<{structure}>());'
                   for label, structure, _ in SIZES)
    program.append("}")
    return dict(
        headers=["stdint.h", ROOT / "kernel-open/modeset_bridge/nv_modeset_abi.h", header.resolve()],
        includes=[Path("/usr/include/libdrm")],
        types=["nv_gpu_info_t"] + [structure for _, structure, _ in SIZES],
        body="\n".join(program) + "\n",
    )


def check_display_abi(header=None):
    out = run_probe(**layout_probe(header if header is not None else resolve_header()))
    expected = {"nv_gpu_info_t": "24:4,12,16"}
    expected.update((label, str(size)) for label, _, size in SIZES)
    got = dict(line.split("=", 1) for line in out.splitlines())
    diffs = [
        {"struct": label, "c_header": got.get(label), "rust": value}
        for label, value in expected.items() if got.get(label) != value
    ]
    return {
        "name": "modeset_and_drm_gem_c_abi_parity",
        "passed": not diffs,
        "cases": len(expected),
        "diffs": diffs,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--header", type=Path, help="NVIDIA nvidia-drm-ioctl.h")
    result = check_display_abi(parser.parse_args().header)
    print(json.dumps(result))
    raise SystemExit(0 if result["passed"] else 1)
