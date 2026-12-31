#!/usr/bin/env python3
"""Prepare one Kbuild Rust crate from the ABI, safe core, and driver sources."""
from __future__ import annotations

import argparse
from pathlib import Path
import re
import shutil


def write_if_changed(path: Path, data: bytes) -> bool:
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists() and path.read_bytes() == data:
        return False
    path.write_bytes(data)
    return True


NESTED_NATIVE_PATHS = {
    "pci_bar_native.rs": "pci_adapter_native::bars",
    "gpu_owner_log.rs": "gpu_owner_native::log",
    "gpu_runtime_native.rs": "gpu_owner_native::runtime",
    "gpu_owner_params.rs": "gpu_owner_native::params",
    "rmapi_globals.rs": "rmapi_ioctl_native::rmapi_globals",
    "rmapi_system_view.rs": "rmapi_ioctl_native::rmapi_system_view",
    "rmapi_pgraph_rc.rs": "rmapi_ioctl_native::rmapi_pgraph_rc",
    "rmapi_events.rs": "rmapi_ioctl_native::rmapi_events",
    "rmapi_pages.rs": "rmapi_ioctl_native::rmapi_pages",
    "rmapi_mmio.rs": "rmapi_ioctl_native::rmapi_mmio",
    "rmapi_host_dma.rs": "rmapi_ioctl_native::rmapi_host_dma",
    "rmapi_device_state.rs": "rmapi_ioctl_native::rmapi_device_state",
    "rmapi_file.rs": "rmapi_ioctl_native::rmapi_file",
    "rmapi_userd.rs": "rmapi_ioctl_native::rmapi_userd",
    "rmapi_pins.rs": "rmapi_ioctl_native::rmapi_pins",
    "uvm_hmm.rs": "uvm_device_native::hmm",
    "uvm_workers.rs": "uvm_device_native::workers",
    "registry_params.rs": "registry_native::params",
    "rmapi_nice.rs": "rmapi_ioctl_native::rmapi_nice",
    "rmapi_pci_node.rs": "rmapi_ioctl_native::rmapi_pci_node",
    "rmapi_proc_gpu.rs": "rmapi_ioctl_native::rmapi_proc_gpu",
    "rmapi_dmabuf.rs": "rmapi_ioctl_native::rmapi_dmabuf",
    "rmapi_kernel_init.rs": "rmapi_ioctl_native::rmapi_kernel_init",
    "rmapi_trace.rs": "rmapi_ioctl_native::rmapi_trace",
    "rmapi_mmap.rs": "rmapi_ioctl_native::rmapi_mmap",
    "dmabuf_vram_native.rs": "dmabuf_native::vram",
}

# These symbols only connect Rust modules inside the unified nvidia_rs crate.
# Standalone oracle objects retain their exported C ABI; Kbuild uses Rust calls.
RUST_ABI_INTRA = {
    "nv_rs_gpu_owner_runtime_stop_bounded", "nv_rs_rmapi_runtime_retirement_pending",
    "nv_rs_clock_store_alloc", "nv_rs_clock_store_free", "nv_rs_disable_ecc",
    "nv_rs_gpu_registry_lock", "nv_rs_gpu_registry_unlock", "nv_rs_pci_bus_master",
    "nv_rs_pci_quiesce_dma", "nv_rs_os_tgid", "nv_rs_os_capable_admin",
    "nv_rs_rmapi_os_ctl_fd_owner", "nv_rs_rmapi_os_lock_user_pages",
    "nv_rs_rmapi_os_unlock_user_pages",
    "nv_rs_firmware_request", "nv_rs_firmware_request_nowarn", "nv_rs_firmware_release",
    "gp102_mask", "gp102_unmask", "gp102_top", "gp102_thread",
    "nv_rs_pci_upstream_max_gen", "nv_rs_registry_msi_options", "nv_rs_pci_drain_removed_dma",
    "nv_rs_irq_close", "nv_rs_irq_close_lost", "nv_rs_pci_bar1_zero",
    "nv_rs_dma_reg_find", "nv_rs_dma_reg_insert", "nv_rs_dma_reg_mark_needs_sync",
    "nv_rs_rmapi_gpu_device_get", "nv_rs_rmapi_gpu_device_live",
    "nv_rs_rmapi_gpu_dma_bits", "nv_rs_rmapi_gpu_negotiate_dma",
    "nv_rs_uvm_dev_get", "nv_rs_uvm_dev_put", "nv_rs_uvm_dma_page_get", "nv_rs_uvm_dma_page_put",
    "nv_rs_rmapi_alloc_destroy", "nv_rs_rmapi_alloc_unmap", "nv_rs_rmapi_alloc_put",
    "nv_rs_gpu_nice_drm_master", "nv_rs_gpu_nice_set_policy", "nv_rs_gpu_nice_has_tracked",
    "nv_rs_gpu_nice_schedule_if_active", "nv_rs_firmware_probe", "nv_rs_gp100_runtime_fallback_log",
    "nv_rs_hbm_clock_backoff_log", "nv_rs_hbm_clock_log",
    "nv_rs_uvm_kvzalloc", "nv_rs_uvm_kvfree", "nv_rs_uvm_cpu_to_dma",
    "nv_rs_ga10x_note", "nv_rs_clock_monotonic_ns",
    "nv_rs_rom_acpi_read", "nv_rs_pci_gpu_id", "nv_rs_gpu_pm_quarantine_state",
    "nv_rs_rmapi_set_power_cap_mw", "nv_rs_rmapi_set_gcx_support", "nv_rs_rmapi_gpu_vbios_version",
    "nv_rs_os_busy_us", "nv_rs_os_schedule_tick", "nv_rs_ga10x_error",
    "nv_rs_gpu_pm_runtime_suspend", "nv_rs_pci_power_get", "nv_rs_pci_power_put",
    "nv_rs_gpu_is_diagnostic_only",
    "nv_rs_modeset_notify_suspend", "nv_rs_modeset_notify_resume", "nv_rs_gpu_owner_wait_diagnostic_open",
    "nv_rs_irq_arm", "nv_rs_irq_quiesce", "nv_rs_pci_suspend_dma_gen",
    "nv_rs_gpu_pm_verify_alive", "nv_rs_gpu_pm_is_suspended", "nv_rs_gpu_owner_runtime_active",
    "nv_rs_gpu_owner_runtime_start", "nv_rs_gpu_owner_set_aer_recovering",
    "nv_rs_rmapi_os_page_dma_batch", "nv_rs_rmapi_os_page_dma",
    "nv_rs_rm_api_lock", "nv_rs_rm_api_unlock", "nv_rs_rmapi_node_trylock",
    "nv_rs_rmapi_node_lock", "nv_rs_rmapi_node_unlock",
    "nv_rs_runtime_park_wait", "nv_rs_runtime_hshub_complete",
    "nv_rs_pci_save_state_master_disabled", "nv_rs_pci_quiesce_retained_dma",
    "nv_rs_uvm_file_release", "nv_rs_uvm_file_mmap",
    "nv_rs_uvm_file_tools_copy",
    "nv_rs_uvm_insert_page", "nv_rs_uvm_alloc_insert_pages",
    "nv_rs_rmapi_os_kernel_address", "nv_rs_clock_store_process_context", "nv_rs_bringup_note",
    "nv_rs_uvm_file_vma_split", "nv_rs_uvm_file_vma_unsplit", "nv_rs_uvm_file_vma_remap_cpu",
    "nv_rs_uvm_file_vma_closed", "nv_rs_rmapi_requeue_replayable_cancelled",
    "nv_rs_pci_bar1_wc_write64", "nv_rs_pci_context_wc_flush",
    "nv_rs_modeset_unregister_gpu", "nv_rs_modeset_retire_gpu",
    "nv_rs_rmapi_dmabuf_unpin", "nv_rs_vram_export_create", "nv_rs_vram_export_append",
    "nv_rs_gpu_module_init_commit", "nv_rs_gpu_module_init_committed",
    "nv_rs_gpu_module_get", "nv_rs_gpu_module_put", "nv_rs_pci_bdf", "nv_rs_pci_dsn", "nv_rs_gm107_elcg",
    "nv_rs_ga10x_hwmon_poll", "nv_rs_hwmon_update_sample", "nv_rs_hwmon_mark_polled",
    "nv_rs_ga10x_sync_clock_overrides", "nv_rs_ga10x_sync_laptop_tgp_overrides",
    "nv_rs_rmapi_execute", "nv_rs_rmapi_reserve_build_version",
    "nv_rs_rmapi_finish_build_version", "nv_rs_rmapi_current_tgid",
    "nv_rs_rmapi_tgid_alive", "nv_rs_rmapi_owns_standard_nodes",
    "nv_rs_rmapi_revoke_runtime_userd", "nv_rs_rmapi_runtime_userd_ready",
    "nv_rs_runtime_request_gr_reset", "nv_rs_runtime_gr_reset_complete",
    "nv_rs_rmapi_engine_events", "nv_rs_rmapi_engine_events_later",
    "nv_rs_rmapi_engine_events_now", "nv_rs_rmapi_file_post",
    "nv_rs_gpu_events", "nv_rs_gpu_events_retry", "nv_rs_gpu_events_dispatch_modeset",
    "nv_rs_gpu_retry_gv100_p0_restore",
    "nv_rs_kcb_lock_acquire", "nv_rs_kcb_lock_release", "nv_rs_rmapi_os_pages_wc",
    "nv_rs_irq_prepare", "nv_rs_irq_prepare_cold_pci", "nv_rs_irq_bind",
    "ga10x_mask", "ga10x_unmask", "ga10x_top", "ga10x_thread",
    "nv_rs_irq_close_notify", "retire_irq_context", "nv_rs_irq_register_cold_pci",
    "nv_rs_irq_cold_capabilities", "nv_rs_irq_mode", "nv_rs_irq_vectors", "nv_rs_irq_msix_boot_timeout",
    "cold_teardown_mask", "cold_teardown_unmask", "cold_teardown_top", "cold_teardown_thread",
    "gv100_unmask_preserving_pfifo", "gv100_mask", "gv100_unmask", "gv100_top", "gv100_thread",
    "chain_mask", "chain_unmask", "chain_top", "chain_thread",
    "gp100_mask", "gp100_unmask", "gp100_top", "gp100_thread",
    "live_irq_mask", "live_irq_unmask", "live_irq_top", "live_irq_thread",
    "nv_rs_pci_get", "nv_rs_pci_put", "nv_rs_pci_device", "nv_rs_pci_is_removed",
}


def direct_native_symbols(root: Path) -> dict[str, str]:
    """Map native definitions included by driver_native to their module paths."""
    driver = (root / "kernel-open/nvidia/driver_native.rs").read_text()
    entries = re.findall(r'\[path = "([^"]+)"\]\s*mod (\w+);', driver)
    found: dict[str, set[str]] = {}
    for filename, module in entries:
        if filename in {"hwmon_native.rs", "hwmon_stub.rs", "platform_driver_native.rs", "rmapi_proc_native.rs"}:
            continue
        source = root / "kernel-open/nvidia" / Path(filename).name
        if not source.exists():
            continue
        for name in re.findall(
            r'(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?extern\s+"C"\s+fn\s+(nv_rs_\w+)\s*\(',
            source.read_text(),
        ):
            found.setdefault(name, set()).add(module)
    for filename, module in NESTED_NATIVE_PATHS.items():
        source = root / "kernel-open/nvidia" / filename
        content = source.read_text()
        for name in re.findall(
            r'(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?extern\s+"C"\s+fn\s+(nv_rs_\w+)\s*\(',
            content,
        ):
            found.setdefault(name, set()).add(module)
        if filename == "gpu_owner_params.rs":
            for name in re.findall(r'\b(?:scalar|map)!\(\s*\w+\s*,\s*(?:\w+\s*,\s*)?(nv_rs_\w+)', content):
                found.setdefault(name, set()).add(module)
        if filename == "pci_bar_native.rs":
            for invocation in re.findall(r'\baperture!\(\s*\w+\s*,\s*(nv_rs_\w+)\s*,\s*(nv_rs_\w+)\s*,\s*(nv_rs_\w+)', content):
                for name in invocation:
                    found.setdefault(name, set()).add(module)
            for invocation in re.findall(r'\bptes!\(\s*\w+\s*,\s*(nv_rs_\w+)\s*,\s*(nv_rs_\w+)', content):
                for name in invocation:
                    found.setdefault(name, set()).add(module)
            for invocation in re.findall(r'\birq_lock!\(\s*(nv_rs_\w+)\s*,\s*(nv_rs_\w+)', content):
                for name in invocation:
                    found.setdefault(name, set()).add(module)
    # Native Rust helpers use the Rust ABI directly.
    for source in (root / "kernel-open/nvidia").glob("*.rs"):
        module = NESTED_NATIVE_PATHS.get(source.name, source.stem)
        for name in re.findall(r"(?m)^pub\(crate\) (?:unsafe )?fn (nv_rs_\w+)\(", source.read_text()):
            found.setdefault(name, set()).add(module)
    return {name: next(iter(modules)) for name, modules in found.items() if len(modules) == 1}


def direct_driver_symbols(root: Path) -> dict[str, str]:
    """Map freestanding definitions included by driver_root to Rust module paths."""
    modules = {
        "lib.rs": "",
        "rmapi_node.rs": "rmapi_node",
        "rmapi_memory.rs": "rmapi_node::memory_os",
        "gpu.rs": "gpu",
        "uvm_node.rs": "uvm_node",
        "gsp_route.rs": "gsp_route",
        "gsp_bringup.rs": "gsp_bringup",
        "modeset_ffi.rs": "modeset_ffi",
        "adapter_start.rs": "adapter_start",
        "gpu_registry.rs": "gpu_registry",
    }
    found: dict[str, set[str]] = {}
    for filename, module in modules.items():
        content = (root / "src/nvidia/kernel" / filename).read_text()
        for name in re.findall(
            r'(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?extern\s+"C"\s+fn\s+(nv_rs_\w+)\s*\(',
            content,
        ):
            found.setdefault(name, set()).add(module)
    unique = {name: next(iter(paths)) for name, paths in found.items() if len(paths) == 1}
    unique["nv_rs_modeset_register_gpu"] = "modeset_ffi"
    unique["nv_rs_modeset_unregister_gpu"] = "modeset_ffi"
    unique["nv_rs_modeset_retire_gpu"] = "modeset_ffi"
    return unique


def direct_import(text: str, symbol: str, path: str) -> str:
    """Move a Rust-to-Rust declaration and its cfg onto a direct import."""
    if f"fn {symbol}(" not in text:
        return text
    pattern = rf"(?m)(?<!\]\n)(?P<cfg>^[ \t]*#\[cfg\([^\n]*\)\]\n)?^[ \t]*fn {symbol}\([^;{{}}]*?\)(?:\s*->\s*[^;{{}}]+)?;"
    imports: list[str] = []

    def remove(match: re.Match[str]) -> str:
        imports.append((match.group("cfg") or "").lstrip() + f"use crate::{path};\n")
        return ""

    text = re.sub(pattern, remove, text)
    return text + ("\n" + "".join(dict.fromkeys(imports)) if imports else "")


def rewrite(source: Path, group: str, root: Path, native: dict[str, str], driver: dict[str, str]) -> str:
    text = source.read_text()
    if group == "native":
        text = text.split("\n// Standalone FFI declarations for individually compiled oracle and guest modules.", 1)[0] + "\n"
    if group == "core":
        if source == root / "src/nvidia/src/lib.rs":
            text = text.replace("#![no_std]\n", "", 1)
        text = text.replace("crate::", "crate::nv_rs_core::")
    if group == "native":
        native_module = NESTED_NATIVE_PATHS.get(source.name, source.stem)
        for symbol, module in native.items():
            if module != native_module:
                text = direct_import(text, symbol, f"{module}::{symbol}")
        for symbol, module in driver.items():
            path = f"{module}::{symbol}" if module else symbol
            text = direct_import(text, symbol, path)
    if group == "driver":
        text = text.replace('#[path = "../src/', '#[path = "../core/')
        driver_module = source.stem if source.name != "lib.rs" else ""
        for symbol, module in driver.items():
            if module != driver_module and module:
                text = direct_import(text, symbol, f"{module}::{symbol}")
        for symbol, module in native.items():
            text = direct_import(text, symbol, f"{module}::{symbol}")
        if source.name == "rmapi_memory.rs":
            text = re.sub(r'(?m)^#\[unsafe\(no_mangle\)\]\n(?=pub unsafe extern "C" fn nv_rs_alloc_reg_)', "", text)
            text = text.replace('pub unsafe extern "C" fn nv_rs_alloc_reg_', 'pub unsafe fn nv_rs_alloc_reg_')
    if group in {"native", "driver"}:
        # The coherent DMA backend is linked into this crate. Only standalone
        # fixtures need its external calling convention.
        dma_calls = {s for s, owner in native.items() if owner == "dma_native" and s.startswith("nv_rs_dma_")}
        # Skip full-source ABI regex scans for functions absent from this module.
        definitions = set(re.findall(r"\bfn\s+(\w+)\s*\(", text))
        for symbol in (RUST_ABI_INTRA | dma_calls) & definitions:
            if group != "native" and symbol in {
                "nv_rs_uvm_kvzalloc", "nv_rs_uvm_kvfree", "nv_rs_uvm_cpu_to_dma",
                "nv_rs_os_busy_us", "nv_rs_os_schedule_tick",
                "nv_rs_bringup_note", "nv_rs_rm_api_lock", "nv_rs_rm_api_unlock",
                "nv_rs_rmapi_node_lock", "nv_rs_rmapi_node_trylock", "nv_rs_rmapi_node_unlock",
            }:
                # The driver group also defines an extern host test stub.
                continue
            text = re.sub(
                rf'(?m)^([ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?)extern "C"(\s+fn\s+{symbol}\s*\()',
                r'\1\2', text,
            )
        for symbol in (
            "nv_rs_hwmon_init", "nv_rs_hwmon_register_dev", "nv_rs_hwmon_unregister_dev",
            "nv_rs_hwmon_update_sample", "nv_rs_hwmon_mark_polled",
            "nv_rs_hwmon_update", "nv_rs_hwmon_set_limits",
        ):
            text = direct_import(text, symbol, f"hwmon_impl::{symbol}")
    text = text.replace("nv_rs_core::forward_timeout_io!", "crate::forward_timeout_io!")
    text = text.replace("crate::crate::forward_timeout_io!", "crate::forward_timeout_io!")
    for name in ("nv_rs_core", "nv_rs_abi"):
        text = re.sub(rf"(?<!crate::)\b{name}::", f"crate::{name}::", text)
    # A symbol declared in both the native ABI block and the standalone FFI
    # section can be discovered twice while rewriting a unified module.
    seen_imports: set[str] = set()
    lines: list[str] = []
    for line in text.splitlines(keepends=True):
        if line.startswith("use crate::") and line.rstrip().endswith(";"):
            if line in seen_imports:
                if lines and lines[-1].lstrip().startswith("#[cfg("):
                    lines.pop()
                continue
            seen_imports.add(line)
        lines.append(line)
    text = "".join(lines)
    if re.search(r"(?m)^[ \t]*fn nv_rs_\w+\s*\(", text):
        raise ValueError(f"unresolved Rust-to-Rust FFI declaration in {source}: " + ", ".join(re.findall(r"(?m)^[ \t]*fn (nv_rs_\w+)\s*\(", text)))
    # Kbuild still uses 2021 for the other modules. The unified crate uses
    # 2024, including its host-compatible ABI declarations.
    text = re.sub(r'(?m)^(\s*)#\[(no_mangle|export_name\s*=\s*"[^"]+"|link_section\s*=\s*"[^"]+")\]',
                  r'\1#[unsafe(\2)]', text)
    text = re.sub(r'(?m)^(\s*)extern ("(?:C|Rust)"\s*\{)', r'\1unsafe extern \2', text)
    return text


def driver_root(root: Path) -> str:
    text = (root / "src/nvidia/kernel/lib.rs").read_text()
    # Root symbols bypass rewrite(). Resolve the load-time inventory getter
    # here as well, since unified parameter getters have Rust linkage only.
    text = direct_import(text, "nv_rs_hardware_inventory", "gpu_owner_native::params::nv_rs_hardware_inventory")
    text = text.replace('pub extern "C" fn nv_rs_pci_admitted(', 'pub fn nv_rs_pci_admitted(')
    text = text.replace("unsafe { nv_rs_hardware_inventory() }", "nv_rs_hardware_inventory()")
    text = text.replace("#![cfg_attr(not(feature = \"host\"), no_std)]\n", "", 1)
    text = text.replace("//! Copied-buffer FFI for the isolated nvidia-rsctl control device.", "// Freestanding driver implementation.", 1)
    text = re.sub(
        r"^(mod (\w+);)$",
        lambda match: f'#[path = "driver/{match.group(2)}.rs"]\n{match.group(1)}',
        text,
        flags=re.M,
    )
    start = text.index('#[cfg(not(feature = "host"))]\n#[panic_handler]')
    brace = text.index("{", start)
    depth = 0
    end = None
    for index in range(brace, len(text)):
        if text[index] == "{":
            depth += 1
        elif text[index] == "}":
            depth -= 1
            if depth == 0:
                end = index + 1
                break
    assert end is not None
    text = text[:start] + text[end:]
    text = text.replace("nv_rs_core::forward_timeout_io!", "crate::forward_timeout_io!")
    text = text.replace("crate::crate::forward_timeout_io!", "crate::forward_timeout_io!")
    for name in ("nv_rs_core", "nv_rs_abi"):
        text = re.sub(rf"(?<!crate::)\b{name}::", f"crate::{name}::", text)
    return text


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    out = (args.out or root / "target/unified-crate").resolve()
    changed = False
    native = direct_native_symbols(root)
    driver = {name: module for name, module in direct_driver_symbols(root).items() if name not in native}
    for group, source in (
        ("core", root / "src/nvidia/src"),
        ("driver", root / "src/nvidia/kernel"),
        ("native", root / "kernel-open/nvidia"),
    ):
        for path in source.rglob("*"):
            if not path.is_file() or (group == "native" and path.suffix != ".rs"):
                continue
            target = out / group / path.relative_to(source)
            data = rewrite(path, group, root, native, driver).encode() if path.suffix == ".rs" else path.read_bytes()
            changed |= write_if_changed(target, data)
    abi = (root / "src/common/abi/src/lib.rs").read_text().replace("#![no_std]\n", "", 1)
    # The 2.6 KiB wire codec is used by user space, never by the kernel crate.
    # Its by-value decode would allocate several kilobytes on the kernel stack.
    start = abi.index("impl Wire for ExportDmaBuf {")
    brace = abi.index("{", start)
    depth = 0
    end = None
    for index in range(brace, len(abi)):
        if abi[index] == "{":
            depth += 1
        elif abi[index] == "}":
            depth -= 1
            if depth == 0:
                end = index + 1
                break
    assert end is not None
    abi = abi[:start] + abi[end:]
    changed |= write_if_changed(out / "abi.rs", abi.encode())
    changed |= write_if_changed(out / "driver_root.rs", driver_root(root).encode())
    stamp = out / "stamp"
    if changed or not stamp.exists():
        stamp.write_text("single-crate source generated\n")


if __name__ == "__main__":
    main()
