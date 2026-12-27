#!/usr/bin/env python3
"""Verify NVIDIA 580.178.04 Pascal TLB method vectors used by the GV100 HAL."""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
R = TOOLS.parent
sys.path.insert(0, str(TOOLS))
from rust_abi_probe import run_probe  # noqa: E402

HOST_METHODS_SHA256 = "44d9d81a9d53015813369806fb9f87f5fc362f145323d98e64dab58f2a532f37"



def resolve_uvm_source_dir():
    candidates = []
    if os.environ.get("NV_RS_KERNEL_SRC"):
        candidates.append(Path(os.environ["NV_RS_KERNEL_SRC"]) / "nvidia-uvm")
    if os.environ.get("NV_RS_ANALYSIS_ROOT"):
        candidates.append(Path(os.environ["NV_RS_ANALYSIS_ROOT"]) / "extracted/kernel/nvidia-uvm")
    candidates.extend([
        Path("/home/geodd/nvidia-driver/analysis-580.178.04/extracted/kernel/nvidia-uvm"),
        Path("/usr/src/nvidia-580.178.04/nvidia-uvm"),
        Path("/usr/src/nvidia-srv-580.178.04/nvidia-uvm"),
    ])
    for candidate in candidates:
        if (candidate / "uvm_pascal_host.c").is_file():
            return candidate
    raise SystemExit(
        "Unable to locate uvm_pascal_host.c; set NV_RS_KERNEL_SRC or NV_RS_ANALYSIS_ROOT."
    )


def function(text, name):
    start = text.rfind("\nvoid ", 0, text.index(name + "(")) + 1
    pos = text.index("{", start)
    level = 1
    end = pos + 1
    while level:
        level += (text[end] == "{") - (text[end] == "}")
        end += 1
    return text[start:end]


PREFIX = r'''
#include <stdint.h>
#include <stdio.h>
#include <assert.h>
#include "clc06f.h"
#include "clb06f.h"
typedef uint32_t NvU32;typedef int uvm_membar_t;
typedef struct {uint64_t address;int aperture;} uvm_gpu_phys_address_t;
typedef struct {uint32_t words[64];unsigned n,hshub;} uvm_push_t;
#define UVM_APERTURE_VID 0
#define UVM_APERTURE_SYS 1
#define UVM_MEMBAR_NONE 0
#define UVM_MEMBAR_GPU 1
#define UVM_MEMBAR_SYS 2
#define UVM_ASSERT_MSG(x,...) assert(x)
#define IS_ALIGNED(x,a) (((x)&((a)-1))==0)
#define FIELD(p,t,f) NV##p##_##t##_##f
#define HWSIZE(p,t,f) ((1?FIELD(p,t,f))-(0?FIELD(p,t,f))+1)
#define HWMASK(p,t,f) ((UINT32_C(1)<<HWSIZE(p,t,f))-1)
#define HWVALUE(p,t,f,v) (((uint32_t)(v)&HWMASK(p,t,f))<<(0?FIELD(p,t,f)))
#define HWCONST(p,t,f,c) HWVALUE(p,t,f,NV##p##_##t##_##f##_##c)
#define NV_PUSH_4U(p,a,x,b,y,c,z,d,w) do{push->words[push->n++]=HWCONST(B06F,DMA,SEC_OP,INC_METHOD)|HWVALUE(B06F,DMA,INCR_ADDRESS,NV##p##_##a>>2)|HWVALUE(B06F,DMA,INCR_SUBCHANNEL,0)|HWVALUE(B06F,DMA,INCR_COUNT,4);push->words[push->n++]=(x);push->words[push->n++]=(y);push->words[push->n++]=(z);push->words[push->n++]=(w);}while(0)
static void uvm_hal_tlb_invalidate_membar(uvm_push_t*,uvm_membar_t);
'''

# The original helper dispatches hshub GPU barriers then the requested barrier.
# Callback plumbing is replaced; the called encoding functions remain original C.
TAIL = r'''
static void uvm_hal_tlb_invalidate_membar(uvm_push_t*p,uvm_membar_t m){if(m==0)return;for(unsigned i=0;i<p->hshub;i++)uvm_hal_pascal_host_membar_gpu(p);if(m==1)uvm_hal_pascal_host_membar_gpu(p);else uvm_hal_pascal_host_membar_sys(p);}
int main(void){uint64_t addresses[]={0,4096,0x12345000ULL,0x12345678000ULL,0x7fffffffffff000ULL};for(unsigned a=0;a<5;a++)for(unsigned ap=0;ap<2;ap++)for(unsigned d=0;d<5;d++)for(unsigned m=0;m<3;m++)for(unsigned h=0;h<3;h++){uvm_push_t p={.hshub=h};uvm_gpu_phys_address_t pdb={addresses[a],ap};uvm_hal_pascal_host_tlb_invalidate_all(&p,pdb,d,m);printf("%llu %u %u %u %u",(unsigned long long)addresses[a],ap,d,m,h);for(unsigned n=0;n<p.n;n++)printf(" %u",p.words[n]);puts("");}}
'''


def rust_rows(uvm_dir):
    constants = {
        "MEM_OP_A": "NVC06F_MEM_OP_A",
        "MAX_LEVEL": "NVC06F_MEM_OP_C_TLB_INVALIDATE_PAGE_TABLE_LEVEL_UP_TO_PDE3",
    }
    fields = {
        "METHOD_ADDRESS": "NVB06F_DMA_INCR_ADDRESS",
        "METHOD_COUNT": "NVB06F_DMA_INCR_COUNT",
        "PDB_LOW": "NVC06F_MEM_OP_C_TLB_INVALIDATE_PDB_ADDR_LO",
        "PDB_HIGH": "NVC06F_MEM_OP_D_TLB_INVALIDATE_PDB_ADDR_HI",
        "LEVEL": "NVC06F_MEM_OP_C_TLB_INVALIDATE_PAGE_TABLE_LEVEL",
    }
    for name, field in fields.items():
        constants[f"{name}_MASK"] = f"FIELD_MASK({field})"
        constants[f"{name}_SHIFT"] = f"(0 ? {field})"
    constants["PDB_LOW_WIDTH"] = f"FIELD_WIDTH({fields['PDB_LOW']})"
    operations = {
        "INC_METHOD": ("NVB06F_DMA_SEC_OP", "INC_METHOD"),
        "GPU_MEMBAR": ("NVC06F_MEM_OP_C_MEMBAR_TYPE", "MEMBAR"),
        "SYS_MEMBAR": ("NVC06F_MEM_OP_C_MEMBAR_TYPE", "SYS_MEMBAR"),
        "MEMBAR": ("NVC06F_MEM_OP_D_OPERATION", "MEMBAR"),
        "VIDEO_PDB": ("NVC06F_MEM_OP_C_TLB_INVALIDATE_PDB_APERTURE", "VID_MEM"),
        "COHERENT_PDB": ("NVC06F_MEM_OP_C_TLB_INVALIDATE_PDB_APERTURE", "SYS_MEM_COHERENT"),
        "GLOBAL_ACK": ("NVC06F_MEM_OP_C_TLB_INVALIDATE_ACK_TYPE", "GLOBALLY"),
        "DISABLE_SYSMEMBAR": ("NVC06F_MEM_OP_A_TLB_INVALIDATE_SYSMEMBAR", "DIS"),
        "ONE_PDB": ("NVC06F_MEM_OP_C_TLB_INVALIDATE_PDB", "ONE"),
        "ENABLE_GPC": ("NVC06F_MEM_OP_C_TLB_INVALIDATE_GPC", "ENABLE"),
        "NO_REPLAY": ("NVC06F_MEM_OP_C_TLB_INVALIDATE_REPLAY", "NONE"),
        "INVALIDATE": ("NVC06F_MEM_OP_D_OPERATION", "MMU_TLB_INVALIDATE"),
    }
    for name, (field, value) in operations.items():
        constants[name] = f"PACK_FIELD({field}, {field}_{value})"
    preamble = """\
#define FIELD_WIDTH(field) ((1 ? field) - (0 ? field) + 1)
#define FIELD_MASK(field) ((1ULL << FIELD_WIDTH(field)) - 1)
#define PACK_FIELD(field, value) (((value) & FIELD_MASK(field)) << (0 ? field))
"""
    return run_probe(
        headers=["clc06f.h", "clb06f.h"], includes=[uvm_dir, uvm_dir.parent / "common/inc"],
        types=[], constants=constants, preamble=preamble,
        body=(TOOLS / "mmu_reference/gv100_tlb.rs").read_text(encoding="utf-8"),
    )


def c_rows(uvm_dir, body):
    with tempfile.TemporaryDirectory() as t:
        p = Path(t)
        (p / "oracle.c").write_text(PREFIX + body + TAIL)
        subprocess.run(
            [
                "cc",
                "-std=c11",
                "-Wall",
                "-Werror",
                "-O2",
                "-I",
                str(uvm_dir),
                "-I",
                str(uvm_dir.parent / "common/inc"),
                str(p / "oracle.c"),
                "-o",
                str(p / "oracle"),
            ],
            check=True,
            timeout=120,
        )
        return subprocess.check_output([str(p / "oracle")], text=True, timeout=60)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference-c", action="store_true",
                        help="also compile the unmodified original NVIDIA host methods")
    args = parser.parse_args(argv)
    uvm_dir = resolve_uvm_source_dir()
    source = (uvm_dir / "uvm_pascal_host.c").read_text()
    body = "\n".join(
        function(source, n)
        for n in [
            "uvm_hal_pascal_host_membar_sys",
            "uvm_hal_pascal_host_membar_gpu",
            "uvm_hal_pascal_host_tlb_invalidate_all",
        ]
    )
    if hashlib.sha256(body.encode()).hexdigest() != HOST_METHODS_SHA256:
        raise SystemExit("NVIDIA Pascal host methods differ from the Rust translation source")
    output = rust_rows(uvm_dir)
    if args.reference_c and output != c_rows(uvm_dir, body):
        raise SystemExit("Rust TLB vectors differ from the original C host methods")
    lines = output.splitlines()
    rows = [list(map(int, line.split())) for line in lines]
    output = [
        "// Generated by tools/check_gv100_tlb_oracle.py from exact shipped C host functions.",
        "pub type Vector = (u64, u8, u8, u8, u32, &'static [u32]);",
        "#[rustfmt::skip]",
        "pub const VECTORS: &[Vector] = &[",
    ]
    for a, ap, d, m, h, *words in rows:
        output.append(f"({a},{ap},{d},{m},{h},&{words}),")
    output.append("];")
    (R / "src/nvidia/src/mmu/tlb_oracle_vectors.rs").write_text("\n".join(output) + "\n")
    report = {
        "passed": True,
        "vectors": len(rows),
        "execution": "Rust translation of pinned host method encoders using NVIDIA GPU class headers",
        "callback_plumbing": "Rust model of the original GPU and system memory-barrier dispatch",
        "source_hashes": {
            str(uvm_dir / n): hashlib.sha256((uvm_dir / n).read_bytes()).hexdigest()
            for n in ["uvm_pascal_host.c", "uvm_hal.c", "uvm_push_macros.h", "clc06f.h", "clb06f.h"]
        },
    }
    report_path = R / "reports/gv100-tlb-oracle.json"
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2) + "\n")
    print(len(rows), "TLB invalidate and memory-barrier vectors")


if __name__ == "__main__":
    main()
