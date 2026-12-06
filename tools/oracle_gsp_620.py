#!/usr/bin/env python3
"""Measure the NVIDIA 620 firmware ABI from Rust bindings to the upstream headers."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_abi_probe import run_probe  # noqa: E402

# Prefer the in-repo reference tree when it is checked out, so the parity check actually runs on a
# machine that has it instead of silently skipping; OPEN_GPU_ROOT still overrides.
_REPO_REFERENCE_ROOT = Path(__file__).resolve().parent.parent / "target" / "ref" / "ogkm"
# Both 620 patch releases the driver is defined for: 620.70.06 (the original 620 workstation drop)
# and 620.73.04 (later installs, and the only one some cards have on disk). The R620 framing this
# oracle checks is the same in both, matching `gsp_image::releases_for_abi(GspAbiVersion::R620)`.
EXPECTED_SOURCE_VERSIONS = ("620.70.06", "620.73.04")


def _read_source_version(tree: str) -> str | None:
    try:
        m = re.search(
            r"^[ \t]*NVIDIA_VERSION[ \t]*:?=[ \t]*([0-9]+(?:\.[0-9]+)+)[ \t]*(?:#.*)?$",
            (Path(tree) / "version.mk").read_text(encoding="utf-8"),
            re.MULTILINE,
        )
    except (OSError, UnicodeError):
        return None
    return m.group(1) if m else None


def _default_open_gpu_root() -> str:
    if _REPO_REFERENCE_ROOT.is_dir():
        return str(_REPO_REFERENCE_ROOT)
    analysis_root = os.environ.get("NV_RS_ANALYSIS_ROOT")
    if analysis_root:
        candidates = [
            *(os.path.join(analysis_root, "reference", f"open-gpu-kernel-modules-{v}") for v in EXPECTED_SOURCE_VERSIONS),
            os.path.join(analysis_root, "reference", "open-gpu-kernel-modules"),
        ]
        for candidate in candidates:
            if os.path.isdir(candidate) and _read_source_version(candidate) in EXPECTED_SOURCE_VERSIONS:
                return candidate
        for candidate in candidates:
            if os.path.isdir(candidate):
                return candidate
    return str(Path.home() / "open-gpu-kernel-modules")


OPEN_GPU_ROOT = os.environ.get("OPEN_GPU_ROOT") or _default_open_gpu_root()

PROBE_PREAMBLE = """\
#include <stdint.h>
#include <stddef.h>

typedef uint8_t  NvU8;
typedef uint16_t NvU16;
typedef uint32_t NvU32;
typedef uint64_t NvU64;
typedef uint32_t NV_STATUS;
typedef size_t   NvLength;
typedef uint8_t  NvBool;
#define NV_INLINE inline
#define NV_ABI_STABLE
#define NVBIT(n) (1U << (n))
#define NV_OFFSETOF(s, m) offsetof(s, m)
#define ct_assert(x) _Static_assert(x, #x)
#define DRF_SHIFT(drf) (0 ? drf)
#define DRF_MASK(drf) (0xFFFFFFFFU >> (31 - ((1 ? drf) - (0 ? drf))))
#define REF_NUM(drf, n) (((NvU32)(n) & DRF_MASK(drf)) << DRF_SHIFT(drf))
#define REF_DEF(drf, d) REF_NUM(drf, drf##d)
#define REF_VAL(drf, v) (((NvU32)(v) >> DRF_SHIFT(drf)) & DRF_MASK(drf))
"""

PROBE_HEADERS = (
    "mctp_format.h",
    "nvdm_format.h",
    "gsp/gsp_fw_wpr_meta.h",
    "vgpu/rpc_global_enums.h",
    "gmcapi/gmcapi_base.h",
    "gmcapi/gmcapi_system_info.h",
    "gmcapi/gmcapi_gsp_config.h",
)

CONSTANTS = {
    "nvdm_type_rm_rpc": "NVDM_TYPE_RM_RPC",
    "nvdm_type_gmcapi": "NVDM_TYPE_GMCAPI",
    "gmcapi_cmd_gsp_init": "GMCAPI_CMD_GSP_INIT",
    "gmcapi_cmd_exec_bl": "GMCAPI_CMD_EXEC_GENERIC_BOOTLOADER",
    "gmcapi_cmd_exec_hs": "GMCAPI_CMD_EXEC_HS_BINARY",
    "gmcapi_cmd_suspend": "GMCAPI_CMD_GSP_SUSPEND",
    "gmcapi_cmd_resume_done": "GMCAPI_CMD_GSP_RESUME_DONE",
    "gmcapi_resp_flag": "GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE",
    "gmcapi_id_mask": "GMCAPI_HEADER_COMMAND_ID_MASK",
    "si_pci_device_id": "NVGMC_SI_PCI_DEVICE_ID",
    "si_pci_sub_device_id": "NVGMC_SI_PCI_SUB_DEVICE_ID",
    "si_pci_revision_id": "NVGMC_SI_PCI_REVISION_ID",
    "si_pci_config_mirror_base": "NVGMC_SI_PCI_CONFIG_MIRROR_BASE",
    "si_pci_config_mirror_size": "NVGMC_SI_PCI_CONFIG_MIRROR_SIZE",
    "si_host_arch": "NVGMC_SI_HOST_ARCH",
    "si_host_os_type": "NVGMC_SI_HOST_OS_TYPE",
    "si_host_page_size": "NVGMC_SI_HOST_PAGE_SIZE",
    "si_timeout_us_vgpu": "NVGMC_SI_DEFAULT_TIMEOUT_US_VGPU",
    "si_timeout_us_graphics": "NVGMC_SI_DEFAULT_TIMEOUT_US_GRAPHICS_MODE",
    "si_timeout_us_compute": "NVGMC_SI_DEFAULT_TIMEOUT_US_COMPUTE_MODE",
    "si_pcie_flags": "NVGMC_SI_PCIE_FLAGS",
    "si_platform_flags": "NVGMC_SI_PLATFORM_FLAGS",
    "si_feature_flags": "NVGMC_SI_FEATURE_FLAGS",
    "si_vf_flags": "NVGMC_SI_VF_FLAGS",
    "si_gpu_phys_addr": "NVGMC_SI_GPU_PHYS_ADDR",
    "si_gpu_phys_fb_addr": "NVGMC_SI_GPU_PHYS_FB_ADDR",
    "si_gpu_phys_inst_addr": "NVGMC_SI_GPU_PHYS_INST_ADDR",
    "si_gpu_phys_io_addr": "NVGMC_SI_GPU_PHYS_IO_ADDR",
    "si_domain_bus_device_func": "NVGMC_SI_NV_DOMAIN_BUS_DEVICE_FUNC",
    "si_console_mem_size": "NVGMC_SI_CONSOLE_MEM_SIZE",
    "si_max_user_va": "NVGMC_SI_MAX_USER_VA",
    "si_kernel_driver_name": "NVGMC_SI_KERNEL_DRIVER_NAME",
    "si_kernel_driver_version": "NVGMC_SI_KERNEL_DRIVER_VERSION_STRING",
    "si_kernel_driver_changelist": "NVGMC_SI_KERNEL_DRIVER_CHANGELIST",
    "si_unstable_interface": "NVGMC_SI_UNSTABLE_INTERFACE_SUPPORT",
    "sc_vbios_revision": "NVGMC_SC_VBIOS_REVISION",
    "sc_internal_client": "NVGMC_SC_INTERNAL_CLIENT_HANDLE",
    "sc_internal_device": "NVGMC_SC_INTERNAL_DEVICE_HANDLE",
    "sc_internal_subdevice": "NVGMC_SC_INTERNAL_SUBDEVICE_HANDLE",
    "sc_fb_length": "NVGMC_SC_FB_LENGTH",
    "sc_bar1_pde_base": "NVGMC_SC_BAR1_PDE_BASE",
    "sc_bar2_pde_base": "NVGMC_SC_BAR2_PDE_BASE",
    "sc_vmmu_segment_size": "NVGMC_SC_VMMU_SEGMENT_SIZE",
    "sc_wpr_non_wpr_heap_offset": "NVGMC_SC_WPR_LAYOUT_NON_WPR_HEAP_OFFSET",
    "sc_wpr_frts_offset": "NVGMC_SC_WPR_LAYOUT_FRTS_OFFSET",
    "sc_gpu_name_string": "NVGMC_SC_GPU_NAME_STRING",
    "sc_gpu_short_name_string": "NVGMC_SC_GPU_SHORT_NAME_STRING",
    "wpr_magic": "GSP_FW_WPR_META_MAGIC",
    "wpr_revision": "GSP_FW_WPR_META_REVISION",
    "wpr_verified": "GSP_FW_WPR_META_VERIFIED",
    "wpr_flag_nvle": "GSP_FW_FLAGS_MULTI_GPU_NVLE_ENABLED",
    "rpc_num_functions": "NV_VGPU_MSG_FUNCTION_NUM_FUNCTIONS",
    "rpc_num_events": "NV_VGPU_MSG_EVENT_NUM_EVENTS",
    "rpc_bind_bar2": "NV_VGPU_MSG_EVENT_BIND_BAR2",
    "rpc_gsp_static_info": "NV_VGPU_MSG_FUNCTION_GET_GSP_STATIC_INFO",
    "rpc_gsp_set_system_info": "NV_VGPU_MSG_FUNCTION_GSP_SET_SYSTEM_INFO",
    "rpc_set_registry": "NV_VGPU_MSG_FUNCTION_SET_REGISTRY",
    "rpc_gsp_init_post_objgpu": "NV_VGPU_MSG_FUNCTION_GSP_INIT_POST_OBJGPU",
    "rpc_init_gsp_trace_crash_buffer": "NV_VGPU_MSG_FUNCTION_INIT_GSP_TRACE_CRASH_BUFFER",
    "rpc_ctrl_gpu_set_migration_block": "NV_VGPU_MSG_FUNCTION_CTRL_GPU_SET_MIGRATION_BLOCK",
    "rpc_ctrl_fifo_vgpu_swrunlist_submit": "NV_VGPU_MSG_FUNCTION_CTRL_FIFO_VGPU_SWRUNLIST_SUBMIT",
    "rpc_ctrl_fifo_vgpu_swrunlist_channel_update": "NV_VGPU_MSG_FUNCTION_CTRL_FIFO_VGPU_SWRUNLIST_CHANNEL_UPDATE",
    "rpc_send_guest_stun": "NV_VGPU_MSG_FUNCTION_SEND_GUEST_STUN_COMPLETION",
}

SIZES = {
    "sizeof_gmcapi_header": "GMCAPI_HEADER",
    "sizeof_wpr_meta": "GspFwWprMeta",
}

OFFSETS = {
    "gmcapi_off_command": ("GMCAPI_HEADER", "command"),
    "gmcapi_off_size": ("GMCAPI_HEADER", "size"),
    "gmcapi_off_sequence": ("GMCAPI_HEADER", "sequence"),
    "gmcapi_off_reserved": ("GMCAPI_HEADER", "reserved"),
    "gmcapi_off_data": ("GMCAPI_HEADER", "data"),
    "offsetof_paging_config": ("GspFwWprMeta", "pagingConfig"),
    "wpr_off_magic": ("GspFwWprMeta", "magic"),
    "wpr_off_revision": ("GspFwWprMeta", "revision"),
    "wpr_off_radix3_addr": ("GspFwWprMeta", "sysmemAddrOfRadix3Elf"),
    "wpr_off_radix3_size": ("GspFwWprMeta", "sizeOfRadix3Elf"),
    "wpr_off_bootloader_addr": ("GspFwWprMeta", "sysmemAddrOfBootloader"),
    "wpr_off_bootloader_size": ("GspFwWprMeta", "sizeOfBootloader"),
    "wpr_off_bl_code": ("GspFwWprMeta", "bootloaderCodeOffset"),
    "wpr_off_bl_data": ("GspFwWprMeta", "bootloaderDataOffset"),
    "wpr_off_bl_manifest": ("GspFwWprMeta", "bootloaderManifestOffset"),
    "wpr_off_sig_addr": ("GspFwWprMeta", "__bindgen_anon_1.__bindgen_anon_1.sysmemAddrOfSignature"),
    "wpr_off_sig_size": ("GspFwWprMeta", "__bindgen_anon_1.__bindgen_anon_1.sizeOfSignature"),
    "wpr_off_rsvd_start": ("GspFwWprMeta", "gspFwRsvdStart"),
    "wpr_off_nonwpr_off": ("GspFwWprMeta", "nonWprHeapOffset"),
    "wpr_off_nonwpr_size": ("GspFwWprMeta", "nonWprHeapSize"),
    "wpr_off_wpr_start": ("GspFwWprMeta", "gspFwWprStart"),
    "wpr_off_heap_off": ("GspFwWprMeta", "gspFwHeapOffset"),
    "wpr_off_heap_size": ("GspFwWprMeta", "gspFwHeapSize"),
    "wpr_off_fw_off": ("GspFwWprMeta", "gspFwOffset"),
    "wpr_off_bootbin": ("GspFwWprMeta", "bootBinOffset"),
    "wpr_off_frts_off": ("GspFwWprMeta", "frtsOffset"),
    "wpr_off_frts_size": ("GspFwWprMeta", "frtsSize"),
    "wpr_off_wpr_end": ("GspFwWprMeta", "gspFwWprEnd"),
    "wpr_off_fb_size": ("GspFwWprMeta", "fbSize"),
    "wpr_off_vga_off": ("GspFwWprMeta", "vgaWorkspaceOffset"),
    "wpr_off_vga_size": ("GspFwWprMeta", "vgaWorkspaceSize"),
    "wpr_off_boot_count": ("GspFwWprMeta", "bootCount"),
    "wpr_off_crash_addr": ("GspFwWprMeta", "__bindgen_anon_2.__bindgen_anon_2.sysmemAddrOfCrashReportQueue"),
    "wpr_off_crash_size": ("GspFwWprMeta", "__bindgen_anon_2.__bindgen_anon_2.sizeOfCrashReportQueue"),
    "wpr_off_vf_partitions": ("GspFwWprMeta", "gspFwHeapVfPartitionCount"),
    "wpr_off_flags": ("GspFwWprMeta", "flags"),
    "wpr_off_pmu_reserved": ("GspFwWprMeta", "pmuReservedSize"),
    "wpr_off_verified": ("GspFwWprMeta", "verified"),
}

EXPECTED_RUST = {
    "mctp_transport_1_1_0_0_0": 0xC0000001,
    "mctp_nvdm_rm_rpc": 0x2510DE7E,
    "mctp_nvdm_gmcapi": 0x2610DE7E,
    "nvdm_type_rm_rpc": 0x25,
    "nvdm_type_gmcapi": 0x26,
    "sizeof_gmcapi_header": 40,
    "gmcapi_cmd_gsp_init": 0x00010001,
    "gmcapi_cmd_exec_bl": 0x00010002,
    "gmcapi_cmd_exec_hs": 0x00010003,
    "gmcapi_cmd_suspend": 0x00010004,
    "gmcapi_cmd_resume_done": 0x00010005,
    "gmcapi_resp_flag": 0x01000000,
    "gmcapi_id_mask": 0x00FFFFFF,
    "gmcapi_off_command": 0x00,
    "gmcapi_off_size": 0x04,
    "gmcapi_off_sequence": 0x08,
    "gmcapi_off_reserved": 0x14,
    "gmcapi_off_data": 0x28,
    "si_pci_device_id": 0x0001,
    "si_pci_sub_device_id": 0x0002,
    "si_pci_revision_id": 0x0003,
    "si_pci_config_mirror_base": 0x0010,
    "si_pci_config_mirror_size": 0x0011,
    "si_host_arch": 0x0070,
    "si_host_os_type": 0x0071,
    "si_host_page_size": 0x0078,
    "si_timeout_us_vgpu": 0x00A0,
    "si_timeout_us_graphics": 0x00A1,
    "si_timeout_us_compute": 0x00A2,
    "si_pcie_flags": 0x1000,
    "si_platform_flags": 0x1001,
    "si_feature_flags": 0x1002,
    "si_vf_flags": 0x1003,
    "si_gpu_phys_addr": 0x1010,
    "si_gpu_phys_fb_addr": 0x1011,
    "si_gpu_phys_inst_addr": 0x1012,
    "si_gpu_phys_io_addr": 0x1013,
    "si_domain_bus_device_func": 0x1020,
    "si_console_mem_size": 0x1031,
    "si_max_user_va": 0x1032,
    "si_kernel_driver_name": 0x1100,
    "si_kernel_driver_version": 0x1101,
    "si_kernel_driver_changelist": 0x1102,
    "si_unstable_interface": 0x1110,
    "sc_vbios_revision": 0x0052,
    "sc_internal_client": 0x0FF0,
    "sc_internal_device": 0x0FF1,
    "sc_internal_subdevice": 0x0FF2,
    "sc_fb_length": 0x1010,
    "sc_bar1_pde_base": 0x1020,
    "sc_bar2_pde_base": 0x1021,
    "sc_vmmu_segment_size": 0x1050,
    "sc_wpr_non_wpr_heap_offset": 0x1080,
    "sc_wpr_frts_offset": 0x1081,
    "sc_gpu_name_string": 0x2000,
    "sc_gpu_short_name_string": 0x2001,
    "sizeof_wpr_meta": 256,
    "wpr_magic": 0xDC3AAE21371A60B3,
    "wpr_revision": 1,
    "wpr_verified": 0xA0A0A0A0A0A0A0A0,
    "offsetof_paging_config": 0xF2,
    "wpr_off_magic": 0x00,
    "wpr_off_revision": 0x08,
    "wpr_off_radix3_addr": 0x10,
    "wpr_off_radix3_size": 0x18,
    "wpr_off_bootloader_addr": 0x20,
    "wpr_off_bootloader_size": 0x28,
    "wpr_off_bl_code": 0x30,
    "wpr_off_bl_data": 0x38,
    "wpr_off_bl_manifest": 0x40,
    "wpr_off_sig_addr": 0x48,
    "wpr_off_sig_size": 0x50,
    "wpr_off_rsvd_start": 0x58,
    "wpr_off_nonwpr_off": 0x60,
    "wpr_off_nonwpr_size": 0x68,
    "wpr_off_wpr_start": 0x70,
    "wpr_off_heap_off": 0x78,
    "wpr_off_heap_size": 0x80,
    "wpr_off_fw_off": 0x88,
    "wpr_off_bootbin": 0x90,
    "wpr_off_frts_off": 0x98,
    "wpr_off_frts_size": 0xA0,
    "wpr_off_wpr_end": 0xA8,
    "wpr_off_fb_size": 0xB0,
    "wpr_off_vga_off": 0xB8,
    "wpr_off_vga_size": 0xC0,
    "wpr_off_boot_count": 0xC8,
    "wpr_off_crash_addr": 0xE0,
    "wpr_off_crash_size": 0xE8,
    "wpr_off_vf_partitions": 0xF0,
    "wpr_off_flags": 0xF1,
    "wpr_off_pmu_reserved": 0xF4,
    "wpr_off_verified": 0xF8,
    "wpr_flag_nvle": 8,
    "rpc_num_functions": 233,
    "rpc_num_events": 0x102E,
    "rpc_bind_bar2": 0x1024,
    "rpc_send_guest_stun": 232,
    "rpc_gsp_static_info": 0x41,
    "rpc_gsp_set_system_info": 0x48,
    "rpc_set_registry": 0x49,
    "rpc_gsp_init_post_objgpu": 0x4A,
    "rpc_init_gsp_trace_crash_buffer": 228,
    "rpc_ctrl_gpu_set_migration_block": 229,
    "rpc_ctrl_fifo_vgpu_swrunlist_submit": 230,
    "rpc_ctrl_fifo_vgpu_swrunlist_channel_update": 231,
}


def inline_header_expr(source, function, arguments, constants):
    """Translate the upstream MCTP helper's OR of bit-field operations to Rust."""
    match = re.search(
        rf"\b{function}\s*\(([^)]*)\)\s*\{{\s*return\s+([^;]+);\s*\}}",
        source, re.DOTALL,
    )
    if match is None:
        raise ValueError(f"Unsupported definition of {function} in mctp_format.h")
    params = [re.fullmatch(r"NvU8\s+([A-Za-z_]\w*)", param.strip())
              for param in match.group(1).split(",")]
    if len(params) != len(arguments) or any(param is None for param in params):
        raise ValueError(f"Unsupported signature of {function} in mctp_format.h")
    arguments = dict(zip((param.group(1) for param in params), arguments, strict=True))
    result = []
    for term in match.group(2).split("|"):
        field_op = re.fullmatch(r"REF_(NUM|DEF)\(\s*(\w+)\s*,\s*(\w+)\s*\)", term.strip())
        if field_op is None:
            raise ValueError(f"Unsupported bit-field operation in {function}: {term.strip()}")
        op, field, value = field_op.groups()
        if op == "DEF":
            value = field + value
        if value in arguments:
            value = arguments[value]
        if not re.fullmatch(r"(?:0[xX][0-9a-fA-F]+|[0-9]+)", value):
            constants[value] = value
            value = f"NV_RS_ABI_{value}"
        mask, shift = f"{field}_MASK", f"{field}_SHIFT"
        constants[mask] = f"DRF_MASK({field})"
        constants[shift] = f"DRF_SHIFT({field})"
        result.append(f"((({value} as u32) & NV_RS_ABI_{mask}) << NV_RS_ABI_{shift})")
    return " | ".join(result)


def probe_config(headers, includes):
    source = headers[0].read_text(encoding="utf-8")
    source = re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.DOTALL)
    constants = {name: name for name in CONSTANTS.values()}
    expressions = {
        "mctp_transport_1_1_0_0_0": inline_header_expr(
            source, "mctpCreateTransportHeader", ("1", "1", "0", "0", "0"), constants
        ),
        "mctp_nvdm_rm_rpc": inline_header_expr(
            source, "mctpCreateNvdmHeader", ("NVDM_TYPE_RM_RPC",), constants
        ),
        "mctp_nvdm_gmcapi": inline_header_expr(
            source, "mctpCreateNvdmHeader", ("NVDM_TYPE_GMCAPI",), constants
        ),
    }
    expressions.update((key, f"NV_RS_ABI_{name} as u64") for key, name in CONSTANTS.items())
    expressions.update((key, f"size_of::<{structure}>()") for key, structure in SIZES.items())
    expressions.update((key, f"offset_of!({structure}, {field})")
                       for key, (structure, field) in OFFSETS.items())
    program = ["use std::mem::{offset_of, size_of};", "", "fn main() {"]
    program.extend(f'    println!("{key}={{}}", {expressions[key]});' for key in EXPECTED_RUST)
    program.append("}")
    return dict(
        headers=headers,
        includes=includes,
        constants=constants,
        types=list(SIZES.values()),
        preamble=PROBE_PREAMBLE,
        body="\n".join(program) + "\n",
    )


def measure_headers(headers, includes):
    out = run_probe(**probe_config(headers, includes))
    return {key: int(value) for key, value in (line.split("=", 1) for line in out.splitlines())}


def main() -> int:
    root = Path(OPEN_GPU_ROOT).resolve()
    includes = (
        root / "src/nvidia/arch/nvalloc/common/inc",
        root / "src/nvidia/inc/kernel",
        root / "src/nvidia/interface",
    )
    report = {
        "name": "gsp_620_70_06_c_header_parity",
        "source_tree": str(root),
        "source_version": None,
        "header_sha256": {},
    }

    def unavailable(reason):
        print(json.dumps({**report, "status": "skipped", "passed": False, "error": reason}))
        return 2

    def failed(reason):
        print(json.dumps({**report, "status": "failed", "passed": False, "error": reason}))
        return 1

    try:
        version = re.search(
            r"^[ \t]*NVIDIA_VERSION[ \t]*:?=[ \t]*([0-9]+(?:\.[0-9]+)+)[ \t]*(?:#.*)?$",
            (root / "version.mk").read_text(encoding="utf-8"),
            re.MULTILINE,
        )
        if version is None:
            return unavailable("version.mk has no NVIDIA_VERSION")
        report["source_version"] = version.group(1)
        if report["source_version"] not in EXPECTED_SOURCE_VERSIONS:
            return unavailable(
                f"expected NVIDIA_VERSION {' or '.join(EXPECTED_SOURCE_VERSIONS)}, "
                f"found {report['source_version']}"
            )

        headers = []
        for name in PROBE_HEADERS:
            header = next((directory / name for directory in includes
                           if (directory / name).is_file()), None)
            if header is None:
                return unavailable(f"missing probe header {name}")
            headers.append(header)
            report["header_sha256"][str(header.relative_to(root))] = hashlib.sha256(
                header.read_bytes()
            ).hexdigest()
    except (OSError, UnicodeError) as exc:
        return unavailable(f"cannot read source tree: {exc}")

    try:
        measured = measure_headers(headers, includes)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        return failed(f"Rust ABI probe failed: {exc}")

    diffs = []
    for k, want in EXPECTED_RUST.items():
        got = measured.get(k)
        if got != want:
            diffs.append({"field": k, "rust": want, "c_620": got})

    result = {
        **report,
        "status": "failed" if diffs else "passed",
        "passed": len(diffs) == 0,
        "checked_fields": len(EXPECTED_RUST),
        "diffs": diffs,
    }
    print(json.dumps(result, indent=2))
    return 0 if not diffs else 1


if __name__ == "__main__":
    sys.exit(main())
