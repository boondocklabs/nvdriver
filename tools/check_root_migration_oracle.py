#!/usr/bin/env python3
"""Check shared-root clipping against the NVIDIA 580.178.04 callback vectors."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

TOOLS = Path(__file__).resolve().parent
R = TOOLS.parent
sys.path.insert(0, str(TOOLS))
from rust_abi_probe import run_rust_probe  # noqa: E402

CALLBACKS_SHA256 = 'c9b95928cbc997205c7a1de35be7faa003a5e80b5513cd8d995e93ac0caaa017'

EXPECTED_RELEASE = '580.178.04'
DEFAULT_ANALYSIS_ROOT = Path.home() / 'nvidia-driver/analysis-580.178.04'
VASPACE_REL = 'nvidia/src/kernel/mem_mgr/gpu_vaspace.c'


def _detect_release(path: Path) -> str | None:
    cur = path.resolve()
    if cur.is_file():
        cur = cur.parent
    for _ in range(7):
        ver_mk = cur / 'version.mk'
        if ver_mk.is_file():
            m = re.search(r'^\s*NVIDIA_VERSION\s*[:?]?=\s*(\S+)', ver_mk.read_text(encoding='utf-8', errors='replace'), re.M)
            if m:
                return m.group(1).strip()
        unix_ver = cur / 'src/common/sdk/nvidia/inc/nvUnixVersion.h'
        if unix_ver.is_file():
            m = re.search(r'#define\s+NV_VERSION_STRING\s+"([^"]+)"', unix_ver.read_text(encoding='utf-8', errors='replace'))
            if m:
                return m.group(1).strip()
        if cur.parent == cur:
            break
        cur = cur.parent
    return None


def find_gpu_vaspace_source() -> Path:
    candidates: list[Path] = []
    for env_name in ('NV_RS_OPEN_GPU_SRC', 'OPEN_GPU_ROOT'):
        val = os.environ.get(env_name)
        if val:
            base = Path(val)
            candidates.extend([base / 'src' / VASPACE_REL, base / VASPACE_REL, base])
    analysis = Path(os.environ.get('NV_RS_ANALYSIS_ROOT', str(DEFAULT_ANALYSIS_ROOT)))
    candidates.append(analysis / f'reference/open-gpu-kernel-modules-{EXPECTED_RELEASE}/src' / VASPACE_REL)
    for candidate in candidates:
        if candidate.is_file() and candidate.name == 'gpu_vaspace.c' and _detect_release(candidate) == EXPECTED_RELEASE:
            return candidate.resolve()
    raise SystemExit(
        f'Cannot find open-gpu-kernel-modules-{EXPECTED_RELEASE} gpu_vaspace.c (matching release metadata required). '
        'Set NV_RS_OPEN_GPU_SRC (or OPEN_GPU_ROOT / NV_RS_ANALYSIS_ROOT).'
    )


def function(text: str, name: str) -> str:
    start = text.rfind('static void', 0, text.index(name + '\n'))
    pos = text.index('{', start)
    level = 1
    end = pos + 1
    while level:
        level += (text[end] == '{') - (text[end] == '}')
        end += 1
    return text[start:end]


PREFIX = r'''
#include <stdint.h>
#include <stdio.h>
#include <assert.h>
typedef uint32_t NvU32;typedef int MMU_WALK_FILL_STATE;
typedef struct {uint64_t vasStart,vaLimitInternal;} OBJGVASPACE;
typedef OBJGVASPACE OBJVASPACE;
typedef struct {OBJGVASPACE*pGVAS;} MMU_WALK_USER_CTX;
typedef struct {int unused;} MMU_FMT_LEVEL;
typedef struct {uint64_t data[4];} MMU_WALK_MEMDESC;
#define staticCast(v,t) ((t*)(v))
#define NV_MAX(a,b) ((a)>(b)?(a):(b))
#define NV_MIN(a,b) ((a)<(b)?(a):(b))
#define NV_ASSERT_OR_RETURN_VOID(v) assert(v)
static NvU32 mmuFmtVirtAddrToEntryIndex(const MMU_FMT_LEVEL*f,uint64_t v){(void)f;return v;}
static void fill(MMU_WALK_USER_CTX*c,const MMU_FMT_LEVEL*f,const MMU_WALK_MEMDESC*m,NvU32 lo,NvU32 hi,MMU_WALK_FILL_STATE state,NvU32*p){(void)c;(void)f;(void)state;for(unsigned i=lo;i<=hi;i++)((MMU_WALK_MEMDESC*)m)->data[i]=0x40;*p=hi-lo+1;}
static void copy(MMU_WALK_USER_CTX*c,const MMU_FMT_LEVEL*f,const MMU_WALK_MEMDESC*s,const MMU_WALK_MEMDESC*d,NvU32 lo,NvU32 hi,NvU32*p){(void)c;(void)f;for(unsigned i=lo;i<=hi;i++)((MMU_WALK_MEMDESC*)d)->data[i]=s->data[i];*p=hi-lo+1;}
static struct {void(*FillEntries)(MMU_WALK_USER_CTX*,const MMU_FMT_LEVEL*,const MMU_WALK_MEMDESC*,NvU32,NvU32,MMU_WALK_FILL_STATE,NvU32*);void(*CopyEntries)(MMU_WALK_USER_CTX*,const MMU_FMT_LEVEL*,const MMU_WALK_MEMDESC*,const MMU_WALK_MEMDESC*,NvU32,NvU32,NvU32*);}g_gmmuWalkCallbacks={fill,copy};
'''

MAIN_C = r'''
int main(void){for(unsigned old=1;old<=4;old++)for(unsigned new=1;new<=4;new++)for(unsigned lo=0;lo<6;lo++)for(unsigned hi=lo;hi<6;hi++){OBJGVASPACE v={lo,hi};MMU_WALK_USER_CTX c={&v};MMU_FMT_LEVEL f={0};MMU_WALK_MEMDESC src={{11,12,13,14}},dst={{99,99,99,99}};NvU32 p=0;_gmmuWalkCBCopyEntries_SkipExternal(&c,&f,&src,&dst,0,(old<new?old:new)-1,&p);if(p!=(old<new?old:new))return 1;if(new>old){_gmmuWalkCBFillEntries_SkipExternal(&c,&f,&dst,old,new-1,0,&p);if(p!=new-old)return 1;}printf("%u %u %u %u",old,new,lo,hi);for(unsigned i=0;i<new;i++)printf(" %llu",(unsigned long long)dst.data[i]);puts("");}return 0;}
'''


def c_rows(source):
    with tempfile.TemporaryDirectory() as t:
        p = Path(t)
        (p / 'oracle.c').write_text(
            PREFIX
            + source
            + MAIN_C,
            encoding='utf-8',
        )
        subprocess.run(
            ['cc', '-std=c11', '-UNDEBUG', '-Wall', '-Werror', '-O2', str(p / 'oracle.c'), '-o', str(p / 'oracle')],
            check=True,
            timeout=120,
        )
        return subprocess.check_output([str(p / 'oracle')], text=True, timeout=60)


def main(argv=None) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference-c', action='store_true',
                        help='also compile the unmodified original NVIDIA callbacks')
    args = parser.parse_args(argv)
    source_path = find_gpu_vaspace_source()
    source = source_path.read_text(encoding='utf-8')
    callbacks = ''.join(
        function(source, name)
        for name in ('_gmmuWalkCBFillEntries_SkipExternal', '_gmmuWalkCBCopyEntries_SkipExternal')
    )
    if hashlib.sha256(callbacks.encode()).hexdigest() != CALLBACKS_SHA256:
        raise SystemExit('NVIDIA shared-root callbacks differ from the Rust translation source')
    output = run_rust_probe(TOOLS / 'mmu_reference/root_migration.rs')
    if args.reference_c and output != c_rows(callbacks):
        raise SystemExit('Rust shared-root vectors differ from the original C callbacks')
    rows = output.splitlines()
    lines = [
        '// Exact580 original shared-root callback clipping with memory-only normal callbacks.',
        'pub type Vector = (u32,u32,u32,u32,&\'static [u64]);',
        '#[rustfmt::skip]',
        'pub const VECTORS: &[Vector] = &[',
    ]
    for row in rows:
        old, new, lo, hi, *data = map(int, row.split())
        lines.append(f'({old},{new},{lo},{hi},&{data}),')
    lines.append('];')
    (R / 'src/nvidia/src/mmu/root_migration_oracle_vectors.rs').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    report = R / 'reports/root-migration-oracle.json'
    report.parent.mkdir(parents=True, exist_ok=True)
    report.write_text(
        json.dumps(
            {
                'passed': True,
                'vectors': len(rows),
                'source': str(source_path),
                'sha256': hashlib.sha256(source_path.read_bytes()).hexdigest(),
                'executed': 'Rust translation of the pinned SkipExternal callbacks with memory-only copy and fill mocks',
            },
            indent=2,
        )
        + '\n',
        encoding='utf-8',
    )
    print(len(rows), 'shared-root copy and fill vectors')


if __name__ == '__main__':
    main()
