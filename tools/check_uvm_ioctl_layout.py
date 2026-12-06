#!/usr/bin/env python3
"""Structure layouts of the /dev/nvidia-uvm ioctl interface, measured in Rust using bindings
from the open-source nvidia-uvm headers of 580.178.04 (evidence class [S]).

Reads the routing table of uvm.c (UVM_ROUTE_CMD_* lines of uvm_ioctl), compiles a
program that prints the size of every parameter structure, the offset of its rmStatus
and, for the commands the libcuda workload issues, the offset and size of every field.
Writes target/uvm/ioctl-layout.txt, which `uvm::ioctl` is tested against.

Available source trees must agree, including the reference tree of the analysis and, when
present, the tree the loaded module was built from (/usr/src/nvidia-srv-580.178.04).
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from rust_abi_probe import run_probe  # noqa: E402

REFERENCE = Path("/home/geodd/nvidia-driver/analysis-580.178.04/reference/"
                 "open-gpu-kernel-modules-580.178.04/kernel-open")
INSTALLED = Path("/usr/src/nvidia-srv-580.178.04")
INSTALLED_FALLBACK = Path("/usr/src/nvidia-580.178.04")


def resolve_source_trees():
    """Return available `(label, kernel_open_root)` source trees in priority order."""
    candidates = []
    env_kernel = os.environ.get("NV_RS_KERNEL_SRC")
    if env_kernel:
        candidates.append(("env", Path(env_kernel)))
    env_analysis = os.environ.get("NV_RS_ANALYSIS_ROOT")
    if env_analysis:
        candidates.append((
            "analysis",
            Path(env_analysis) / "reference/open-gpu-kernel-modules-580.178.04/kernel-open",
        ))
        candidates.append(("analysis_extracted", Path(env_analysis) / "extracted/kernel"))
    candidates.extend([
        ("reference", REFERENCE),
        ("installed", INSTALLED),
        ("installed", INSTALLED_FALLBACK),
    ])
    found = []
    seen = set()
    for label, tree in candidates:
        if not (tree / "nvidia-uvm/uvm.c").is_file() or not (tree / "common/inc").is_dir():
            continue
        key = tree.resolve()
        if key in seen:
            continue
        seen.add(key)
        found.append((label, tree))
    return found
FIELDS = {
    "UVM_INITIALIZE": ("flags", "rmStatus"),
    "UVM_MM_INITIALIZE": ("uvmFd", "rmStatus"),
    "UVM_PAGEABLE_MEM_ACCESS": ("pageableMemAccess", "rmStatus"),
    "UVM_REGISTER_GPU": ("gpu_uuid", "numaEnabled", "numaNodeId", "rmCtrlFd", "hClient",
                         "hSmcPartRef", "rmStatus"),
    "UVM_UNREGISTER_GPU": ("gpu_uuid", "rmStatus"),
    "UVM_CREATE_RANGE_GROUP": ("rangeGroupId", "rmStatus"),
    "UVM_DESTROY_RANGE_GROUP": ("rangeGroupId", "rmStatus"),
    "UVM_SET_RANGE_GROUP": ("rangeGroupId", "requestedBase", "length", "rmStatus"),
    "UVM_PREVENT_MIGRATION_RANGE_GROUPS": ("rangeGroupIds", "numGroupIds", "rmStatus"),
    "UVM_ALLOW_MIGRATION_RANGE_GROUPS": ("rangeGroupIds", "numGroupIds", "rmStatus"),
    "UVM_MIGRATE_RANGE_GROUP": ("rangeGroupId", "destinationUuid", "rmStatus"),
    "UVM_SET_PREFERRED_LOCATION": ("requestedBase", "length", "preferredLocation",
                                   "preferredCpuNumaNode", "rmStatus"),
    "UVM_UNSET_PREFERRED_LOCATION": ("requestedBase", "length", "rmStatus"),
    "UVM_SET_ACCESSED_BY": ("requestedBase", "length", "accessedByUuid", "rmStatus"),
    "UVM_UNSET_ACCESSED_BY": ("requestedBase", "length", "accessedByUuid", "rmStatus"),
    "UVM_ENABLE_READ_DUPLICATION": ("requestedBase", "length", "rmStatus"),
    "UVM_DISABLE_READ_DUPLICATION": ("requestedBase", "length", "rmStatus"),
    "UVM_MIGRATE": ("base", "length", "destinationUuid", "flags", "semaphoreAddress",
                    "semaphorePayload", "cpuNumaNode", "userSpaceStart", "userSpaceLength",
                    "rmStatus"),
    "UVM_DISCARD": ("base", "length", "flags", "rmStatus"),
    "UVM_PAGEABLE_MEM_ACCESS_ON_GPU": ("gpu_uuid", "pageableMemAccess", "rmStatus"),
    "UVM_ENABLE_PEER_ACCESS": ("gpuUuidA", "gpuUuidB", "rmStatus"),
    "UVM_DISABLE_PEER_ACCESS": ("gpuUuidA", "gpuUuidB", "rmStatus"),
    "UVM_REGISTER_GPU_VASPACE": ("gpuUuid", "rmCtrlFd", "hClient", "hVaSpace", "rmStatus"),
    "UVM_UNREGISTER_GPU_VASPACE": ("gpuUuid", "rmStatus"),
    "UVM_REGISTER_CHANNEL": ("gpuUuid", "rmCtrlFd", "hClient", "hChannel", "base", "length",
                             "rmStatus"),
    "UVM_UNREGISTER_CHANNEL": ("gpuUuid", "hClient", "hChannel", "rmStatus"),
    "UVM_CREATE_EXTERNAL_RANGE": ("base", "length", "rmStatus"),
    "UVM_MAP_EXTERNAL_ALLOCATION": ("base", "length", "offset", "perGpuAttributes",
                                    "gpuAttributesCount", "rmCtrlFd", "hClient", "hMemory",
                                    "rmStatus"),
    "UVM_FREE": ("base", "length", "rmStatus"),
    "UVM_MAP_DYNAMIC_PARALLELISM_REGION": ("base", "length", "gpuUuid", "rmStatus"),
    "UVM_ALLOC_SEMAPHORE_POOL": ("base", "length", "perGpuAttributes", "gpuAttributesCount",
                                 "rmStatus"),
    "UVM_VALIDATE_VA_RANGE": ("base", "length", "rmStatus"),
}
ATTRIBUTES = ("gpuUuid", "gpuMappingType", "gpuCachingType", "gpuFormatType", "gpuElementBits",
              "gpuCompressionType")


def routes(uvm_c):
    """(name, init check, heap-allocated block) in the order of uvm_ioctl."""
    found = re.findall(r"UVM_ROUTE_CMD_(STACK|ALLOC)_(NO_INIT|INIT)_CHECK\((UVM_[A-Z0-9_]+),",
                       uvm_c)
    return [(name, check == "INIT", storage == "ALLOC") for storage, check, name in found]


def field_line(label, structure, field):
    return (
        f'    println!("{label} {{:x}} {{:x}}", offset_of!({structure}, {field}), '
        f'field_size(|p: *const {structure}| unsafe {{ addr_of!((*p).{field}) }}));'
    )


def layout_probe(uvm, include):
    table = routes((uvm / "uvm.c").read_text())
    if len(table) != 45:
        raise RuntimeError(f"expected 45 UVM ioctl routes in {uvm / 'uvm.c'}, found {len(table)}")
    program = [
        "use std::{mem::{offset_of, size_of}, ptr::addr_of};",
        "",
        "// The closure names the field type and is never called.",
        "fn field_size<S, F>(_: fn(*const S) -> *const F) -> usize { size_of::<F>() }",
        "",
        "fn main() {",
    ]
    for name, check, heap in table:
        structure = name + "_PARAMS"
        program.append(
            f'    println!("ioctl {{:x}} {name} {{:x}} {{:x}} {int(check)} {int(heap)}", '
            f'NV_RS_ABI_{name} as u32, size_of::<{structure}>(), offset_of!({structure}, rmStatus));'
        )
        for field in FIELDS.get(name, ()):
            program.append(field_line(f"field {name} {field}", structure, field))
    program.append('    println!("attributes {:x}", size_of::<UvmGpuMappingAttributes>());')
    for field in ATTRIBUTES:
        program.append(field_line(f"attribute {field}", "UvmGpuMappingAttributes", field))
    constants = [("UVM_DEINITIALIZE", "u32"), ("UVM_MAX_GPUS", "u32"), ("UVM_INIT_FLAGS_MASK", "u64")]
    for name, ty in constants:
        program.append(f'    println!("constant {name} {{:x}}", NV_RS_ABI_{name} as {ty});')
    program.append("}")
    return dict(
        headers=[uvm / "uvm_linux_ioctl.h"],
        includes=[uvm, include],
        types=[name + "_PARAMS" for name, _, _ in table] + ["UvmGpuMappingAttributes"],
        constants=[name for name, _, _ in table] + [name for name, _ in constants],
        body="\n".join(program) + "\n",
    )


def layout(uvm, include):
    return run_probe(**layout_probe(uvm, include))


def main(argv=None):
    parser = argparse.ArgumentParser(description="Compute /dev/nvidia-uvm ioctl struct layouts.")
    parser.add_argument("--check", action="store_true",
                        help="Verify target/uvm/ioctl-layout.txt matches the computed layout.")
    args = parser.parse_args(argv)

    source_trees = resolve_source_trees()
    if not source_trees:
        raise SystemExit(
            "Unable to locate NVIDIA 580.178.04 nvidia-uvm sources; "
            "set NV_RS_KERNEL_SRC or NV_RS_ANALYSIS_ROOT."
        )

    first_label, first_tree = source_trees[0]
    text = layout(first_tree / "nvidia-uvm", first_tree / "common/inc")
    trees = [first_label]
    for label, tree in source_trees[1:]:
        other = layout(tree / "nvidia-uvm", tree / "common/inc")
        if other != text:
            raise SystemExit(f"the {label} ({tree}) and {first_label} ({first_tree}) sources disagree")
        trees.append(label)

    text = ("# /dev/nvidia-uvm ioctl layouts from the public source; see "
            "tools/check_uvm_ioctl_layout.py\n" + text)
    target = ROOT / "target/uvm/ioctl-layout.txt"
    target.parent.mkdir(parents=True, exist_ok=True)
    if args.check:
        if not target.is_file() or target.read_text() != text:
            raise SystemExit("layout record differs from the checked copy")
    else:
        target.write_text(text)
    print(json.dumps(dict(record=str(target.relative_to(ROOT)), trees=trees,
                          sha256=hashlib.sha256(text.encode()).hexdigest(),
                          ioctls=text.count("\nioctl "), fields=text.count("\nfield "))))


if __name__ == "__main__":
    main()
