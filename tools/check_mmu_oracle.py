#!/usr/bin/env python3
"""Generate differential vectors from pinned C encoders with a Rust harness."""
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

R = Path(__file__).resolve().parents[1]
D = R / "abi/mmu"


def verify_provenance(mmu_dir=D):
    for rec in json.loads((mmu_dir / "provenance.json").read_text()):
        actual = hashlib.sha256((mmu_dir / rec["copy"]).read_bytes()).hexdigest()
        if actual != rec["sha256"]:
            raise SystemExit(
                f"provenance SHA-256 mismatch for {rec['copy']}: {actual} != {rec['sha256']}"
            )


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


def read_vectors():
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or Path.home() / ".cargo/bin/rustc"
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        objects = []
        for arch in ("maxwell", "pascal", "volta", "turing", "hopper"):
            source = work / f"{arch}.c"
            source.write_text(encoder_source(arch))
            obj = source.with_suffix(".o")
            subprocess.run(["cc", "-std=c11", "-Wall", "-Werror", "-O2", "-c", source, "-o", obj], check=True)
            objects.extend(["-C", f"link-arg={obj}"])
        exe = work / "oracle"
        subprocess.run(
            [rustc, "--edition=2024", R / "tools/mmu_oracle_harness.rs", *objects, "-o", exe],
            cwd=R,
            check=True,
        )
        tables = []
        for kind in ("pte", "pde"):
            out = subprocess.check_output([exe, kind], text=True)
            tables.append([tuple(map(int, line.split())) for line in out.splitlines()])
        return tables


def main():
    verify_provenance(D)
    vectors, pdes = read_vectors()

    lines = [
        "// Actual shipped C encoder outputs; tools/check_mmu_oracle.py",
        "pub const VECTORS:&[(u8,u8,u8,u8,u64,u64)]=&[",
    ] + [str(v).replace(" ", "") + "," for v in vectors] + ["];"]
    (R / "src/nvidia/src/mmu/oracle_vectors.rs").write_text("\n".join(lines) + "\n")
    (R / "src/nvidia/src/mmu/pde_oracle_vectors.rs").write_text(
        "// Actual shipped Volta C PDE helpers\npub const PDE_VECTORS:&[(u8,u8,u8,u8,u64)]=&[\n"
        + "\n".join(str(v).replace(" ", "") + "," for v in pdes)
        + "\n];\n"
    )

    report_path = R / "reports/mmu-oracle.json"
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report = {
        "passed": True,
        "actual_C_vectors": len(vectors),
        "source_hashes_verified": True,
        "compiler": "cc -std=c11 -Wall -Werror -O2 -c",
        "execution": "Rust harness invoking the extracted C encoders; no target driver code executed",
        "actual_C_PDE_vectors": len(pdes),
    }
    report_path.write_text(json.dumps(report, indent=2) + "\n")
    print(len(vectors), "actual C vectors")
    print(len(pdes), "actual C PDE vectors")


if __name__ == "__main__":
    main()
