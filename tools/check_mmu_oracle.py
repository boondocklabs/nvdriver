#!/usr/bin/env python3
"""Check the MMU oracle against the pinned NVIDIA C vectors."""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

R = Path(__file__).resolve().parents[1]
D = R / "abi/mmu"
COMPILE_TIMEOUT = 60
ORACLE_TIMEOUT = 30
ORACLE_ARCHES = ("maxwell", "pascal", "volta", "turing", "hopper")


def verify_provenance(mmu_dir=D):
    seen = set()
    for rec in json.loads((mmu_dir / "provenance.json").read_text()):
        name = rec["copy"]
        if name in seen:
            raise SystemExit(f"duplicate provenance entry for {name}")
        seen.add(name)
        actual = hashlib.sha256((mmu_dir / name).read_bytes()).hexdigest()
        if actual != rec["sha256"]:
            raise SystemExit(
                f"provenance SHA-256 mismatch for {rec['copy']}: {actual} != {rec['sha256']}"
            )
    required = {f"{arch}_{suffix}" for arch in ORACLE_ARCHES for suffix in ("mmu.c", "dev_mmu.h")}
    if missing := required - seen:
        raise SystemExit(f"missing provenance entries: {', '.join(sorted(missing))}")


def function(text, name, exported_as=None):
    start = text.rfind("static ", 0, text.index(name + "("))
    pos = text.index("{", start)
    level = 1
    end = pos + 1
    while level:
        level += (text[end] == "{") - (text[end] == "}")
        end += 1
    definition = text[start:end]
    if exported_as is not None:
        return definition.removeprefix("static ").replace(f"{name}(", f"{exported_as}(", 1)
    return definition


PREFIX = r'''
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <assert.h>
typedef uint64_t NvU64;typedef uint8_t NvU8;typedef int uvm_aperture_t;typedef int uvm_prot_t;
#define UVM_PAGE_SIZE_4K 4096ULL
#define UVM_PAGE_SIZE_64K 65536ULL
#define UVM_PROT_NONE 0
#define UVM_PROT_READ_ONLY 1
#define UVM_PROT_READ_WRITE 2
#define UVM_PROT_READ_WRITE_ATOMIC 3
#define UVM_APERTURE_VID 0
#define UVM_APERTURE_SYS 1
#define UVM_APERTURE_PEER_0 2
#define UVM_APERTURE_PEER_7 9
#define UVM_APERTURE_SYS_NON_COHERENT 10
#define UVM_APERTURE_PEER_ID(a) ((a)-2)
#define UVM_MMU_PTE_FLAGS_CACHED 1
#define UVM_MMU_PTE_FLAGS_ACCESS_COUNTERS_DISABLED 2
#define UVM_MMU_PTE_FLAGS_MASK 3
#define UVM_ASSERT(x) assert(x)
#define UVM_ASSERT_MSG(x,...) assert(x)
#define NV_FALSE 0
#define CAT_(a,b) a##b
#define CAT(a,b) CAT_(a,b)
#define FIELD(p,t,f) NV##p##_##t##_##f
#define SIZE_(f) ((1?f)-(0?f)+1)
#define HWSIZE(p,t,f) SIZE_(FIELD(p,t,f))
#define HWMASK64(p,t,f) ((UINT64_C(1)<<HWSIZE(p,t,f))-1)
#define HWVALUE64(p,t,f,v) (((uint64_t)(v)&HWMASK64(p,t,f))<<((0?FIELD(p,t,f))%64))
#define HWCONST64(p,t,f,c) HWVALUE64(p,t,f,NV##p##_##t##_##f##_##c)
'''


# The Volta reference functions only access these members. Keep their C
# declarations in sync with the Rust harness's repr(C) fixtures.
PDE_TYPES = r'''typedef uint32_t NvU32;
typedef struct {
    struct { uint64_t address; int aperture; } addr;
} uvm_mmu_page_table_alloc_t;
extern struct { struct { bool enabled; } ats; } g_uvm_global;
'''


def encoder_source(arch):
    source = (D / f"{arch}_mmu.c").read_text()
    pte = f"make_pte_{arch}"
    unmapped_arch = "pascal" if arch in ("volta", "turing") else arch
    unmapped_source = (D / f"{unmapped_arch}_mmu.c").read_text()
    helpers = [
        function(source, pte, pte),
        # The same original helper can produce arch-specific results through
        # the current translation unit's hardware reference header.
        function(unmapped_source, f"unmapped_pte_{unmapped_arch}", f"oracle_unmapped_{arch}"),
    ]
    if arch == "hopper":
        helpers[:0] = [
            "\n".join(line for line in source.splitlines() if line.startswith("#define NV_MMU_VER3_PTE_ADDRESS_")),
            function(source, "pte_pcf"),
        ]
    if arch == "volta":
        helpers.append(PDE_TYPES)
        for name in ("single_pde_volta", "big_half_pde_volta", "small_half_pde_volta"):
            helpers.append(function(source, name, name))
    return PREFIX + f'\n#include "{D}/{arch}_dev_mmu.h"\n' + "\n".join(helpers) + "\n"


def check_encoder(work, label, extra_flags=()):
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or Path.home() / ".cargo/bin/rustc"
    exe = work / f"oracle-{label}"
    subprocess.run(
        [rustc, "--edition=2024", R / "tools/mmu_oracle_harness.rs", *extra_flags, "-o", exe],
        cwd=R,
        check=True,
        timeout=COMPILE_TIMEOUT,
    )
    print(f"Checking {label} encoder against pinned C vectors", flush=True)
    subprocess.run([exe, "check"], check=True, timeout=ORACLE_TIMEOUT)


def c_reference_flags(work):
    flags = ["--cfg", "mmu_oracle_c"]
    for arch in ORACLE_ARCHES:
        source = work / f"{arch}.c"
        source.write_text(encoder_source(arch))
        obj = source.with_suffix(".o")
        subprocess.run(["cc", "-std=c11", "-Wall", "-Werror", "-O2", "-c", source, "-o", obj], check=True, timeout=ORACLE_TIMEOUT)
        flags.extend(["-C", f"link-arg={obj}"])
    return flags


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--reference-c",
        action="store_true",
        help="also compile the original C encoders and cross-check the pinned vectors",
    )
    args = parser.parse_args()
    verify_provenance(D)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        check_encoder(work, "Rust")
        if args.reference_c:
            check_encoder(work, "original C", c_reference_flags(work))


if __name__ == "__main__":
    main()
