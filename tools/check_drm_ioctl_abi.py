#!/usr/bin/env python3
"""Check NVIDIA 580 DRM and NVKMS ioctl layouts and 620 explicit sync.

Rust probes measure ioctl numbers, constants, sizes, alignment and field
layouts using bindings generated independently from NVIDIA and nvdriver ABI
headers. The report also checks the native DRM descriptor table and the
actual Rust NvRsKmsGpuCaps definition against their ABI references.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from rust_abi_probe import run_probe

ROOT = Path(__file__).resolve().parents[1]
STOCK_NVIDIA_SRC = Path(os.environ.get("STOCK_NVIDIA_SRC", "/usr/src/nvidia-580.178.04"))

STOCK_DRM_IOCTL_H = STOCK_NVIDIA_SRC / "nvidia-drm" / "nvidia-drm-ioctl.h"
STOCK_NVKMS_IOCTL_H = STOCK_NVIDIA_SRC / "nvidia-modeset" / "nvkms-ioctl.h"
STOCK_COMMON_INC = STOCK_NVIDIA_SRC / "common" / "inc"

RS_DRM_ABI_H = ROOT / "tests" / "drm" / "nvidia_ioctl_abi.h"
RS_DRM_IOCTLS_RS = ROOT / "kernel-open" / "nvidia-drm" / "drm_ioctls_native.rs"
RS_KMS_ABI_H = ROOT / "kernel-open" / "nvidia-modeset" / "nv_rs_kms_abi.h"
RS_MODESET_FFI_RS = ROOT / "src" / "nvidia" / "kernel" / "modeset_ffi.rs"

# All 24 NVIDIA 580.178.04 DRM ioctls:
#   (suffix, expected_cmd_index, struct_name_or_None, tuple_of_field_names)
DRM_IOCTL_SPECS: tuple[tuple[str, int, str | None, tuple[str, ...]], ...] = (
    (
        "GET_CRTC_CRC32",
        0x00,
        "drm_nvidia_get_crtc_crc32_params",
        ("crtc_id", "crc32"),
    ),
    (
        "GEM_IMPORT_NVKMS_MEMORY",
        0x01,
        "drm_nvidia_gem_import_nvkms_memory_params",
        ("mem_size", "nvkms_params_ptr", "nvkms_params_size", "handle", "__pad"),
    ),
    (
        "GEM_IMPORT_USERSPACE_MEMORY",
        0x02,
        "drm_nvidia_gem_import_userspace_memory_params",
        ("size", "address", "handle"),
    ),
    (
        "GET_DEV_INFO",
        0x03,
        "drm_nvidia_get_dev_info_params",
        (
            "gpu_id",
            "mig_device",
            "primary_index",
            "supports_alloc",
            "generic_page_kind",
            "page_kind_generation",
            "sector_layout",
            "supports_sync_fd",
            "supports_semsurf",
        ),
    ),
    (
        "FENCE_SUPPORTED",
        0x04,
        None,
        (),
    ),
    (
        "PRIME_FENCE_CONTEXT_CREATE",
        0x05,
        "drm_nvidia_prime_fence_context_create_params",
        (
            "handle",
            "index",
            "size",
            "import_mem_nvkms_params_ptr",
            "import_mem_nvkms_params_size",
            "event_nvkms_params_ptr",
            "event_nvkms_params_size",
        ),
    ),
    (
        "GEM_PRIME_FENCE_ATTACH",
        0x06,
        "drm_nvidia_gem_prime_fence_attach_params",
        ("handle", "fence_context_handle", "sem_thresh", "__pad"),
    ),
    (
        "GET_CLIENT_CAPABILITY",
        0x08,
        "drm_nvidia_get_client_capability_params",
        ("capability", "value"),
    ),
    (
        "GEM_EXPORT_NVKMS_MEMORY",
        0x09,
        "drm_nvidia_gem_export_nvkms_memory_params",
        ("handle", "__pad", "nvkms_params_ptr", "nvkms_params_size"),
    ),
    (
        "GEM_MAP_OFFSET",
        0x0A,
        "drm_nvidia_gem_map_offset_params",
        ("handle", "__pad", "offset"),
    ),
    (
        "GEM_ALLOC_NVKMS_MEMORY",
        0x0B,
        "drm_nvidia_gem_alloc_nvkms_memory_params",
        ("handle", "block_linear", "compressible", "__pad0", "memory_size", "flags", "__pad1"),
    ),
    (
        "GET_CRTC_CRC32_V2",
        0x0C,
        "drm_nvidia_get_crtc_crc32_v2_params",
        ("crtc_id", "crc32"),
    ),
    (
        "GEM_EXPORT_DMABUF_MEMORY",
        0x0D,
        "drm_nvidia_gem_export_dmabuf_memory_params",
        ("handle", "__pad", "nvkms_params_ptr", "nvkms_params_size"),
    ),
    (
        "GEM_IDENTIFY_OBJECT",
        0x0E,
        "drm_nvidia_gem_identify_object_params",
        ("handle", "object_type"),
    ),
    (
        "DMABUF_SUPPORTED",
        0x0F,
        None,
        (),
    ),
    (
        "GET_DPY_ID_FOR_CONNECTOR_ID",
        0x10,
        "drm_nvidia_get_dpy_id_for_connector_id_params",
        ("connectorId", "dpyId"),
    ),
    (
        "GET_CONNECTOR_ID_FOR_DPY_ID",
        0x11,
        "drm_nvidia_get_connector_id_for_dpy_id_params",
        ("dpyId", "connectorId"),
    ),
    (
        "GRANT_PERMISSIONS",
        0x12,
        "drm_nvidia_grant_permissions_params",
        ("fd", "dpyId", "type"),
    ),
    (
        "REVOKE_PERMISSIONS",
        0x13,
        "drm_nvidia_revoke_permissions_params",
        ("dpyId", "type"),
    ),
    (
        "SEMSURF_FENCE_CTX_CREATE",
        0x14,
        "drm_nvidia_semsurf_fence_ctx_create_params",
        ("index", "nvkms_params_ptr", "nvkms_params_size", "handle", "__pad"),
    ),
    (
        "SEMSURF_FENCE_CREATE",
        0x15,
        "drm_nvidia_semsurf_fence_create_params",
        ("fence_context_handle", "timeout_value_ms", "wait_value", "fd", "__pad"),
    ),
    (
        "SEMSURF_FENCE_WAIT",
        0x16,
        "drm_nvidia_semsurf_fence_wait_params",
        ("fence_context_handle", "fd", "pre_wait_value", "post_wait_value"),
    ),
    (
        "SEMSURF_FENCE_ATTACH",
        0x17,
        "drm_nvidia_semsurf_fence_attach_params",
        ("handle", "fence_context_handle", "timeout_value_ms", "shared", "wait_value"),
    ),
    (
        "GET_DRM_FILE_UNIQUE_ID",
        0x18,
        "drm_nvidia_get_drm_file_unique_id_params",
        ("id",),
    ),
)

DRM_HELPER_STRUCTS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("drm_nvidia_crtc_crc32", ("value", "supported", "__pad0", "__pad1")),
    (
        "drm_nvidia_crtc_crc32_v2_out",
        ("compositorCrc32", "rasterGeneratorCrc32", "outputCrc32"),
    ),
)

DRM_CONSTANTS: tuple[str, ...] = (
    "NV_GEM_ALLOC_NO_SCANOUT",
    "NV_GEM_OBJECT_NVKMS",
    "NV_GEM_OBJECT_DMABUF",
    "NV_GEM_OBJECT_USERMEMORY",
    "NV_GEM_OBJECT_UNKNOWN",
)

NVKMS_IOCTL_FIELDS: tuple[str, ...] = ("cmd", "size", "address")

FIXTURE_PREAMBLE = """\
#include <stdint.h>
#include <stdbool.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int32_t s32;
#ifndef __aligned
#define __aligned(x) __attribute__((__aligned__(x)))
#endif
struct page;
"""


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


DRM_IOCTL_SPECS_620: tuple[tuple[str, int, str | None, tuple[str, ...]], ...] = (
    (
        "SEMSURF_EXPORT_TO_SYNCOBJ_POINT",
        0x1D,
        "drm_nvidia_semsurf_export_to_syncobj_point_params",
        ("fence_context_handle", "syncobj_handle", "wait_value", "syncobj_point"),
    ),
    (
        "SYNCOBJ_GET_SYNCFD",
        0x1E,
        "drm_nvidia_syncobj_get_syncfd_params",
        ("syncobj_handle", "fd", "syncobj_point"),
    ),
)

STOCK_620_NVIDIA_SRC = Path(os.environ.get("STOCK_620_NVIDIA_SRC", "/usr/src/nvidia-620.73.04"))
STOCK_620_DRM_IOCTL_H = STOCK_620_NVIDIA_SRC / "nvidia-drm" / "nv_drm_common_ioctl.h"


def read_rust_ioctl_table() -> dict[str, tuple[int, str, int, str]]:
    source = RS_DRM_IOCTLS_RS.read_text(encoding="utf-8")
    source = re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)
    entries = re.findall(
        r'ioctl!\(\s*(0x[0-9a-f]+),\s*(\w+),\s*(\d+),\s*(\w+),\s*c"NVIDIA_([A-Z0-9_]+)"',
        source,
    )
    table = {}
    for index, direction, size, permission, name in entries:
        if name in table:
            raise ValueError(f"Duplicate DRM ioctl descriptor {name}")
        table[name] = (int(index, 16), direction, int(size), permission)
    return table


def extract_c_struct_fields(source_text: str, struct_name: str) -> list[str]:
    """Parse ordered field names of a flat C struct definition."""
    m = re.search(
        rf"\bstruct\s+{re.escape(struct_name)}\s*\{{(.*?)\}}\s*;",
        source_text,
        re.DOTALL,
    )
    if m is None:
        raise ValueError(f"Could not find 'struct {struct_name}' definition")
    body = re.sub(r"/\*.*?\*/", "", m.group(1), flags=re.DOTALL)
    body = re.sub(r"//.*", "", body)
    fields: list[str] = []
    for raw_stmt in body.split(";"):
        stmt = raw_stmt.strip()
        if not stmt:
            continue
        # Strip trailing attributes such as __aligned(8) or NV_ALIGN_BYTES(8).
        stmt = re.sub(r"\b(?:__aligned|NV_ALIGN_BYTES)\s*\([^)]*\)", "", stmt).strip()
        # Handle array declarators if any (e.g., pad[2]).
        stmt = re.sub(r"\[[^\]]*\]", "", stmt).strip()
        ident_match = re.search(r"([A-Za-z_][A-Za-z0-9_]*)\s*$", stmt)
        if ident_match is None:
            raise ValueError(f"Cannot parse field name from '{raw_stmt.strip()}' in struct {struct_name}")
        fields.append(ident_match.group(1))
    return fields


def extract_rust_struct_block(source_text: str, struct_name: str) -> tuple[str, list[str]]:
    """Extract a `#[repr(C)] pub struct <Name> { ... }` block and its ordered field names."""
    pattern = re.compile(
        rf"((?:#\[[^\]]+\]\s*)+)pub\s+struct\s+{re.escape(struct_name)}\s*\{{(.*?)\}}",
        re.DOTALL,
    )
    m = pattern.search(source_text)
    if m is None:
        raise ValueError(f"Could not find 'pub struct {struct_name}' in modeset_ffi.rs")
    attrs = m.group(1)
    if not re.search(r"#\[\s*repr\s*\(\s*C\s*\)\s*\]", attrs):
        raise ValueError(f"Rust struct {struct_name} is missing #[repr(C)]")
    body = re.sub(r"//.*", "", m.group(2))
    fields: list[str] = []
    for raw_line in body.split(","):
        line = raw_line.strip()
        if not line:
            continue
        fm = re.match(r"^(?:pub(?:\([^)]*\))?\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*:", line)
        if fm is None:
            raise ValueError(f"Cannot parse Rust field '{line}' in {struct_name}")
        fields.append(fm.group(1))
    return m.group(0), fields


def struct_measurements(structure, fields):
    measurements = {}
    for field in fields:
        # Bindgen adds a suffix to C identifiers that are Rust keywords.
        member = "type_" if field == "type" else field
        measurements[field] = {
            "offset": f"offset_of!({structure}, {member})",
            "size": (f"field_size(|p: *const {structure}| "
                     f"unsafe {{ addr_of!((*p).{member}) }})"),
        }
    return {
        "struct_size": f"size_of::<{structure}>()",
        "struct_align": f"align_of::<{structure}>()",
        "fields": measurements,
    }


def expressions(measurements):
    for value in measurements.values():
        if isinstance(value, dict):
            yield from expressions(value)
        else:
            yield value


def read_measurements(measurements, values):
    return {
        key: read_measurements(value, values) if isinstance(value, dict) else int(next(values))
        for key, value in measurements.items()
    }


def measurements_probe(measurements, *, headers, types, includes=(), constants=(),
                       preamble="", clang_args=()):
    program = [
        "use std::{mem::{align_of, offset_of, size_of}, ptr::addr_of};",
        "",
        "fn field_size<S, F>(_: fn(*const S) -> *const F) -> usize { size_of::<F>() }",
        "",
        "fn main() {",
    ]
    program.extend(f'    println!("{{}}", {value});' for value in expressions(measurements))
    program.append("}")
    return dict(
        headers=headers, types=types, includes=includes, constants=constants,
        preamble=preamble, clang_args=clang_args, body="\n".join(program) + "\n",
    )


def measure(measurements, **kwargs):
    out = run_probe(**measurements_probe(measurements, **kwargs))
    values = iter(out.splitlines())
    result = read_measurements(measurements, values)
    if next(values, None) is not None:
        raise ValueError("ABI probe returned extra measurements")
    return result


def drm_probe(header, *, stock, specs=DRM_IOCTL_SPECS):
    constants = list(DRM_CONSTANTS)
    structures = [structure for structure, _ in DRM_HELPER_STRUCTS]
    ioctls = {}
    for suffix, _, structure, fields in specs:
        cmd, ioctl_nr = f"DRM_NVIDIA_{suffix}", f"DRM_IOCTL_NVIDIA_{suffix}"
        constants.extend([cmd, ioctl_nr])
        entry = {"cmd_index": f"NV_RS_ABI_{cmd} as u64", "ioctl_nr": f"NV_RS_ABI_{ioctl_nr} as u64"}
        if structure is None:
            entry.update(struct_size=0, struct_align=0, fields={})
        else:
            structures.append(structure)
            entry.update(struct_measurements(structure, fields))
        ioctls[suffix] = entry
    measurements = {
        "ioctls": ioctls,
        "helper_structs": {
            structure: struct_measurements(structure, fields)
            for structure, fields in DRM_HELPER_STRUCTS
        },
        "constants": {name: f"NV_RS_ABI_{name} as u64" for name in DRM_CONSTANTS},
    }
    return measurements, dict(
        headers=["stdint.h", header] if stock else ["drm/drm.h", header],
        types=structures,
        constants=constants,
        preamble="" if stock else FIXTURE_PREAMBLE,
        clang_args=["-DNV_LINUX"] if stock else [],
    )


def nvkms_probe(header, *, stock):
    if stock:
        structure = "NvKmsIoctlParams"
        prefix = "NVKMS_IOCTL_"
    else:
        structure = "nv_rs_nvkms_ioctl_params"
        prefix = "NV_RS_NVKMS_IOCTL_"
    constants = dict(magic=prefix + "MAGIC", cmd=prefix + "CMD", ioctl_iowr=prefix + "IOWR")
    measurements = {key: f"NV_RS_ABI_{name} as u64" for key, name in constants.items()}
    measurements.update(struct_measurements(structure, NVKMS_IOCTL_FIELDS))
    return measurements, dict(
        headers=["stdint.h", "linux/ioctl.h", header] if stock else [header],
        includes=[STOCK_COMMON_INC] if stock else [],
        types=[structure],
        constants=constants.values(),
        preamble="" if stock else FIXTURE_PREAMBLE,
    )


def compile_and_run_rust(source: str, label: str) -> dict:
    with tempfile.TemporaryDirectory(prefix=f"nvrs-abi-{label}-") as td:
        src_path = Path(td) / f"{label}.rs"
        exe_path = Path(td) / label
        src_path.write_text(source, encoding="utf-8")
        cmd = ["rustc", "-O", "--edition=2021", str(src_path), "-o", str(exe_path)]
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=120, check=False)
        if res.returncode != 0:
            raise RuntimeError(
                f"Rust probe '{label}' failed to compile:\nCMD: {' '.join(cmd)}\nSTDERR:\n{res.stderr}"
            )
        out = subprocess.check_output([str(exe_path)], text=True, timeout=30)
        return json.loads(out)


def verify_drm_ioctl_abi() -> dict:
    stock_text = STOCK_DRM_IOCTL_H.read_text(encoding="utf-8")
    rs_uapi_snippet = RS_DRM_ABI_H.read_text(encoding="utf-8")
    rs_table = read_rust_ioctl_table()

    # Completeness checks against the stock header and Rust dispatch table.
    spec_suffixes = {s for s, _, _, _ in DRM_IOCTL_SPECS}
    stock_cmd_suffixes = set(re.findall(r"^\s*#\s*define\s+DRM_NVIDIA_([A-Z0-9_]+)\b", stock_text, re.M))
    stock_ioctl_suffixes = set(
        re.findall(r"^\s*#\s*define\s+DRM_IOCTL_NVIDIA_([A-Z0-9_]+)\b", stock_text, re.M)
    )
    stock_structs = set(re.findall(r"\bstruct\s+(drm_nvidia_[a-z0-9_]+)\s*\{", stock_text))
    spec_structs = {st for _, _, st, _ in DRM_IOCTL_SPECS if st is not None} | {
        st for st, _ in DRM_HELPER_STRUCTS
    }
    rs_table_suffixes = set(rs_table)

    completeness_diffs: list[dict] = []
    if stock_cmd_suffixes != spec_suffixes:
        completeness_diffs.append(
            {
                "check": "stock_cmd_macro_set",
                "missing_in_spec": sorted(stock_cmd_suffixes - spec_suffixes),
                "extra_in_spec": sorted(spec_suffixes - stock_cmd_suffixes),
            }
        )
    if stock_ioctl_suffixes != spec_suffixes:
        completeness_diffs.append(
            {
                "check": "stock_ioctl_macro_set",
                "missing_in_spec": sorted(stock_ioctl_suffixes - spec_suffixes),
                "extra_in_spec": sorted(spec_suffixes - stock_ioctl_suffixes),
            }
        )
    if stock_structs != spec_structs:
        completeness_diffs.append(
            {
                "check": "stock_struct_set",
                "missing_in_spec": sorted(stock_structs - spec_structs),
                "extra_in_spec": sorted(spec_structs - stock_structs),
            }
        )
    all_specs = DRM_IOCTL_SPECS + DRM_IOCTL_SPECS_620
    expected_table = {spec[0] for spec in all_specs}
    if rs_table_suffixes != expected_table:
        completeness_diffs.append(
            {
                "check": "nvidia_rs_drm_ioctl_table_registration",
                "missing_in_table": sorted(expected_table - rs_table_suffixes),
                "extra_in_table": sorted(rs_table_suffixes - expected_table),
            }
        )

    # Verify every field present in both ABI headers matches our spec.
    for _suffix, _idx, st_name, fields in DRM_IOCTL_SPECS:
        if st_name is None:
            continue
        parsed_stock_fields = extract_c_struct_fields(stock_text, st_name)
        if tuple(parsed_stock_fields) != fields:
            completeness_diffs.append(
                {
                    "check": f"stock_fields:{st_name}",
                    "stock_header_fields": parsed_stock_fields,
                    "spec_fields": list(fields),
                }
            )
        parsed_rs_fields = extract_c_struct_fields(rs_uapi_snippet, st_name)
        if tuple(parsed_rs_fields) != fields:
            completeness_diffs.append(
                {
                    "check": f"rs_fields:{st_name}",
                    "rs_fields": parsed_rs_fields,
                    "spec_fields": list(fields),
                }
            )
    for st_name, fields in DRM_HELPER_STRUCTS:
        parsed_stock_fields = extract_c_struct_fields(stock_text, st_name)
        if tuple(parsed_stock_fields) != fields:
            completeness_diffs.append(
                {
                    "check": f"stock_fields:{st_name}",
                    "stock_header_fields": parsed_stock_fields,
                    "spec_fields": list(fields),
                }
            )
        parsed_rs_fields = extract_c_struct_fields(rs_uapi_snippet, st_name)
        if tuple(parsed_rs_fields) != fields:
            completeness_diffs.append(
                {
                    "check": f"rs_fields:{st_name}",
                    "rs_fields": parsed_rs_fields,
                    "spec_fields": list(fields),
                }
            )

    stock_measurements, stock_args = drm_probe(STOCK_DRM_IOCTL_H, stock=True)
    fixture_measurements, fixture_args = drm_probe(RS_DRM_ABI_H, stock=False, specs=all_specs)
    stock_data = measure(stock_measurements, **stock_args)
    rs_data = measure(fixture_measurements, **fixture_args)

    diffs: list[dict] = list(completeness_diffs)
    ioctl_results: list[dict] = []

    # 580 lacks explicit sync. When 620 headers are unavailable verify its
    # encoded command numbers against the documented Linux UAPI.
    if STOCK_620_DRM_IOCTL_H.is_file():
        measurements, args = drm_probe(STOCK_620_DRM_IOCTL_H, stock=True, specs=DRM_IOCTL_SPECS_620)
        stock_data["ioctls"].update(measure(measurements, **args)["ioctls"])
    else:
        for spec, number in zip(DRM_IOCTL_SPECS_620, (0x4018645D, 0xC010645E), strict=True):
            name = spec[0]
            stock_data["ioctls"][name] = dict(rs_data["ioctls"][name], ioctl_nr=number)

    for suffix, expected_idx, struct_name, fields in all_specs:
        s_entry = stock_data["ioctls"][suffix]
        r_entry = rs_data["ioctls"][suffix]
        entry_diffs: list[dict] = []
        if suffix in rs_table:
            index, direction, size, permission = rs_table[suffix]
            ioctl_number = s_entry["ioctl_nr"]
            expected_direction = {"NONE": 0, "WRITE": 1, "READ_WRITE": 3}.get(direction)
            required_permission = (
                "MASTER" if suffix in {"GRANT_PERMISSIONS", "REVOKE_PERMISSIONS"}
                else "0" if suffix == "GET_CLIENT_CAPABILITY"
                else "RENDER"
            )
            if (index, expected_direction, size, permission) != (
                expected_idx, ioctl_number >> 30, (ioctl_number >> 16) & 0x3fff, required_permission,
            ):
                entry_diffs.append(
                    {"item": f"Rust DRM descriptor {suffix}", "descriptor": rs_table[suffix]}
                )

        if s_entry["cmd_index"] != expected_idx or r_entry["cmd_index"] != expected_idx:
            entry_diffs.append(
                {
                    "item": f"DRM_NVIDIA_{suffix}.cmd_index",
                    "expected": expected_idx,
                    "stock": s_entry["cmd_index"],
                    "rs": r_entry["cmd_index"],
                }
            )
        if s_entry["ioctl_nr"] != r_entry["ioctl_nr"]:
            entry_diffs.append(
                {
                    "item": f"DRM_IOCTL_NVIDIA_{suffix}.ioctl_nr",
                    "stock": hex(s_entry["ioctl_nr"]),
                    "rs": hex(r_entry["ioctl_nr"]),
                }
            )
        if s_entry["struct_size"] != r_entry["struct_size"]:
            entry_diffs.append(
                {
                    "item": f"sizeof(struct {struct_name})",
                    "stock": s_entry["struct_size"],
                    "rs": r_entry["struct_size"],
                }
            )
        if s_entry["struct_align"] != r_entry["struct_align"]:
            entry_diffs.append(
                {
                    "item": f"_Alignof(struct {struct_name})",
                    "stock": s_entry["struct_align"],
                    "rs": r_entry["struct_align"],
                }
            )
        for field in fields:
            sf = s_entry["fields"][field]
            rf = r_entry["fields"][field]
            if sf != rf:
                entry_diffs.append(
                    {
                        "item": f"struct {struct_name}.{field}",
                        "stock": sf,
                        "rs": rf,
                    }
                )
        diffs.extend(entry_diffs)
        ioctl_results.append(
            {
                "name": f"DRM_IOCTL_NVIDIA_{suffix}",
                "stock_header_checked": suffix in spec_suffixes or STOCK_620_DRM_IOCTL_H.is_file(),
                "cmd_index": r_entry["cmd_index"],
                "ioctl_nr": r_entry["ioctl_nr"],
                "struct_name": struct_name,
                "struct_size": r_entry["struct_size"],
                "field_count": len(fields),
                "passed": len(entry_diffs) == 0,
                "diffs": entry_diffs,
            }
        )

    helper_results: list[dict] = []
    for struct_name, fields in DRM_HELPER_STRUCTS:
        s_entry = stock_data["helper_structs"][struct_name]
        r_entry = rs_data["helper_structs"][struct_name]
        h_diffs: list[dict] = []
        if s_entry["struct_size"] != r_entry["struct_size"]:
            h_diffs.append(
                {
                    "item": f"sizeof(struct {struct_name})",
                    "stock": s_entry["struct_size"],
                    "rs": r_entry["struct_size"],
                }
            )
        if s_entry["struct_align"] != r_entry["struct_align"]:
            h_diffs.append(
                {
                    "item": f"_Alignof(struct {struct_name})",
                    "stock": s_entry["struct_align"],
                    "rs": r_entry["struct_align"],
                }
            )
        for field in fields:
            if s_entry["fields"][field] != r_entry["fields"][field]:
                h_diffs.append(
                    {
                        "item": f"struct {struct_name}.{field}",
                        "stock": s_entry["fields"][field],
                        "rs": r_entry["fields"][field],
                    }
                )
        diffs.extend(h_diffs)
        helper_results.append(
            {
                "struct_name": struct_name,
                "struct_size": r_entry["struct_size"],
                "field_count": len(fields),
                "passed": len(h_diffs) == 0,
                "diffs": h_diffs,
            }
        )

    const_results: list[dict] = []
    for const in DRM_CONSTANTS:
        sv = stock_data["constants"][const]
        rv = rs_data["constants"][const]
        ok = sv == rv
        if not ok:
            diffs.append({"item": const, "stock": sv, "rs": rv})
        const_results.append({"name": const, "value": rv, "passed": ok})

    return {
        "passed": len(diffs) == 0,
        "ioctl_count": len(ioctl_results),
        "ioctls": ioctl_results,
        "helper_structs": helper_results,
        "constants": const_results,
        "diffs": diffs,
    }


def verify_nvkms_ioctl_abi() -> dict:
    stock_fields = extract_c_struct_fields(
        STOCK_NVKMS_IOCTL_H.read_text(encoding="utf-8"), "NvKmsIoctlParams"
    )
    rs_fields = extract_c_struct_fields(
        RS_KMS_ABI_H.read_text(encoding="utf-8"), "nv_rs_nvkms_ioctl_params"
    )
    diffs: list[dict] = []
    if tuple(stock_fields) != NVKMS_IOCTL_FIELDS or tuple(rs_fields) != NVKMS_IOCTL_FIELDS:
        diffs.append(
            {
                "item": "NvKmsIoctlParams.field_list",
                "stock": stock_fields,
                "rs": rs_fields,
                "expected": list(NVKMS_IOCTL_FIELDS),
            }
        )

    stock_measurements, stock_args = nvkms_probe(STOCK_NVKMS_IOCTL_H, stock=True)
    fixture_measurements, fixture_args = nvkms_probe(RS_KMS_ABI_H, stock=False)
    stock_data = measure(stock_measurements, **stock_args)
    rs_data = measure(fixture_measurements, **fixture_args)

    for key in ("magic", "cmd", "ioctl_iowr", "struct_size", "struct_align"):
        if stock_data[key] != rs_data[key]:
            diffs.append({"item": key, "stock": stock_data[key], "rs": rs_data[key]})
    for field in NVKMS_IOCTL_FIELDS:
        if stock_data["fields"][field] != rs_data["fields"][field]:
            diffs.append(
                {
                    "item": f"NvKmsIoctlParams.{field}",
                    "stock": stock_data["fields"][field],
                    "rs": rs_data["fields"][field],
                }
            )

    return {
        "passed": len(diffs) == 0,
        "ioctl_iowr": rs_data["ioctl_iowr"],
        "struct_size": rs_data["struct_size"],
        "struct_align": rs_data["struct_align"],
        "fields": rs_data["fields"],
        "diffs": diffs,
    }


def verify_kms_gpu_caps_abi() -> dict:
    c_header_text = RS_KMS_ABI_H.read_text(encoding="utf-8")
    rust_src_text = RS_MODESET_FFI_RS.read_text(encoding="utf-8")

    c_fields = extract_c_struct_fields(c_header_text, "nv_rs_kms_gpu_caps")
    rust_struct_def, rust_fields = extract_rust_struct_block(rust_src_text, "NvRsKmsGpuCaps")

    diffs: list[dict] = []
    if c_fields != rust_fields:
        diffs.append(
            {
                "item": "field_list_and_order",
                "c_fields": c_fields,
                "rust_fields": rust_fields,
            }
        )

    c_data = measure(
        struct_measurements("nv_rs_kms_gpu_caps", c_fields),
        headers=[RS_KMS_ABI_H], types=["nv_rs_kms_gpu_caps"], preamble=FIXTURE_PREAMBLE,
    )

    # Build Rust probe embedding the exact struct extracted from src/nvidia/kernel/modeset_ffi.rs
    r_lines = [
        "#![allow(dead_code)]",
        "use core::mem::{align_of, offset_of, size_of, size_of_val};",
        rust_struct_def,
        "fn main() {",
        "    let sample = NvRsKmsGpuCaps::default();",
        '    println!("{{");',
        '    println!("  \\"struct_size\\": {},", size_of::<NvRsKmsGpuCaps>());',
        '    println!("  \\"struct_align\\": {},", align_of::<NvRsKmsGpuCaps>());',
        '    println!("  \\"fields\\": {{");',
    ]
    for i, field in enumerate(rust_fields):
        comma = "," if i + 1 < len(rust_fields) else ""
        r_lines.append(
            f'    println!("    \\"{field}\\": {{{{\\"offset\\": {{}}, \\"size\\": {{}}}}}}{comma}", '
            f"offset_of!(NvRsKmsGpuCaps, {field}), size_of_val(&sample.{field}));"
        )
    r_lines.extend(['    println!("  }}");', '    println!("}}");', "}"])
    rust_data = compile_and_run_rust("\n".join(r_lines) + "\n", "rust_gpu_caps")

    for key in ("struct_size", "struct_align"):
        if c_data[key] != rust_data[key]:
            diffs.append({"item": key, "c": c_data[key], "rust": rust_data[key]})

    common_fields = [f for f in c_fields if f in rust_data["fields"]]
    for field in common_fields:
        if c_data["fields"][field] != rust_data["fields"][field]:
            diffs.append(
                {
                    "item": f"NvRsKmsGpuCaps.{field}",
                    "c": c_data["fields"][field],
                    "rust": rust_data["fields"][field],
                }
            )

    return {
        "passed": len(diffs) == 0,
        "struct_size": c_data["struct_size"],
        "struct_align": c_data["struct_align"],
        "field_count": len(c_fields),
        "c_fields": c_data["fields"],
        "rust_fields": rust_data["fields"],
        "diffs": diffs,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify DRM & NVKMS C/Rust ABI parity against 580.178.04.")
    parser.add_argument("--json", action="store_true", help="Emit full machine-readable JSON report only")
    args = parser.parse_args()

    required_files = (
        STOCK_DRM_IOCTL_H,
        STOCK_NVKMS_IOCTL_H,
        STOCK_COMMON_INC / "nvtypes.h",
        RS_DRM_ABI_H,
        RS_DRM_IOCTLS_RS,
        RS_KMS_ABI_H,
        RS_MODESET_FFI_RS,
    )
    missing = [str(p) for p in required_files if not p.is_file()]
    if missing:
        err = {"status": "error", "passed": False, "missing_files": missing}
        print(json.dumps(err, indent=2), file=sys.stderr)
        return 2

    drm_res = verify_drm_ioctl_abi()
    nvkms_res = verify_nvkms_ioctl_abi()
    caps_res = verify_kms_gpu_caps_abi()

    overall_passed = drm_res["passed"] and nvkms_res["passed"] and caps_res["passed"]
    report = {
        "name": "nvidia_580_178_04_drm_nvkms_abi_parity",
        "status": "PASS" if overall_passed else "FAIL",
        "passed": overall_passed,
        "files_sha256": {
            str(STOCK_DRM_IOCTL_H): sha256_file(STOCK_DRM_IOCTL_H),
            str(STOCK_NVKMS_IOCTL_H): sha256_file(STOCK_NVKMS_IOCTL_H),
            str(RS_DRM_ABI_H.relative_to(ROOT)): sha256_file(RS_DRM_ABI_H),
            str(RS_DRM_IOCTLS_RS.relative_to(ROOT)): sha256_file(RS_DRM_IOCTLS_RS),
            str(RS_KMS_ABI_H.relative_to(ROOT)): sha256_file(RS_KMS_ABI_H),
            str(RS_MODESET_FFI_RS.relative_to(ROOT)): sha256_file(RS_MODESET_FFI_RS),
        },
        "drm_ioctls": drm_res,
        "nvkms_ioctl": nvkms_res,
        "kms_gpu_caps": caps_res,
    }

    if args.json:
        print(json.dumps(report, indent=2))
        return 0 if overall_passed else 1

    print("[1/3] DRM UAPI: tests/drm/nvidia_ioctl_abi.h and Rust dispatch vs stock nvidia-drm-ioctl.h")
    for entry in drm_res["ioctls"]:
        tag = "PASS" if entry["passed"] else "FAIL"
        st_desc = (
            f"sizeof({entry['struct_name']})={entry['struct_size']} ({entry['field_count']} fields)"
            if entry["struct_name"]
            else "DRM_IO (no payload struct)"
        )
        print(
            f"  [{tag}] {entry['name']:<44} cmd=0x{entry['cmd_index']:02x} "
            f"ioctl=0x{entry['ioctl_nr']:08x} {st_desc}"
        )
    for helper in drm_res["helper_structs"]:
        tag = "PASS" if helper["passed"] else "FAIL"
        print(
            f"  [{tag}] helper struct {helper['struct_name']:<30} "
            f"sizeof={helper['struct_size']} ({helper['field_count']} fields)"
        )
    for const in drm_res["constants"]:
        tag = "PASS" if const["passed"] else "FAIL"
        print(f"  [{tag}] constant {const['name']:<35} value=0x{const['value']:x}")
    if drm_res["diffs"]:
        print("  DIFFS:", json.dumps(drm_res["diffs"], indent=2))

    print("\n[2/3] NVKMS ioctl ABI: kernel-open/nvidia-modeset/nv_rs_kms_abi.h vs stock nvkms-ioctl.h")
    tag = "PASS" if nvkms_res["passed"] else "FAIL"
    field_summary = ", ".join(
        f"{k}@{nvkms_res['fields'][k]['offset']}(sz={nvkms_res['fields'][k]['size']})"
        for k in NVKMS_IOCTL_FIELDS
    )
    print(
        f"  [{tag}] NV_RS_NVKMS_IOCTL_IOWR == NVKMS_IOCTL_IOWR "
        f"(0x{nvkms_res['ioctl_iowr']:08x}) sizeof={nvkms_res['struct_size']} "
        f"align={nvkms_res['struct_align']} [{field_summary}]"
    )
    if nvkms_res["diffs"]:
        print("  DIFFS:", json.dumps(nvkms_res["diffs"], indent=2))

    print("\n[3/3] KAPI C/Rust ABI: nv_rs_kms_abi.h struct nv_rs_kms_gpu_caps vs modeset_ffi.rs NvRsKmsGpuCaps")
    tag = "PASS" if caps_res["passed"] else "FAIL"
    print(
        f"  [{tag}] struct nv_rs_kms_gpu_caps == #[repr(C)] NvRsKmsGpuCaps "
        f"sizeof={caps_res['struct_size']} align={caps_res['struct_align']} "
        f"({caps_res['field_count']} fields exact offset & size parity)"
    )
    if caps_res["diffs"]:
        print("  DIFFS:", json.dumps(caps_res["diffs"], indent=2))

    total_drm_fields = sum(e["field_count"] for e in drm_res["ioctls"]) + sum(
        h["field_count"] for h in drm_res["helper_structs"]
    )
    print(
        f"\nSUMMARY: {'PASS' if overall_passed else 'FAIL'} "
        f"({len(drm_res['ioctls'])} DRM ioctls, {total_drm_fields} DRM fields, "
        f"NVKMS ioctl + 3 fields, NvRsKmsGpuCaps + {caps_res['field_count']} C/Rust fields)"
    )
    return 0 if overall_passed else 1


if __name__ == "__main__":
    sys.exit(main())
