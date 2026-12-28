#!/usr/bin/env python3
"""Build the freestanding i386 RM control probe with the Rust i686 Linux target."""
import argparse
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent.parent
ALLOWED_NODES = ('/dev/nvidiactl', '/dev/nvidia-rsctl')


def main(argv=None) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--node', required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args(argv)
    if args.node not in ALLOWED_NODES:
        raise SystemExit('Explicit original or replacement control node required')
    source = ROOT / 'tests/oracles/compat32-client.rs'
    if not source.is_file():
        raise SystemExit(f'compat32 probe source not found: {source}')
    args.out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            os.environ.get('RUSTC', 'rustc'),
            '--edition=2024', '--target=i686-unknown-linux-gnu', '-D', 'warnings',
            '-C', 'opt-level=2', '-C', 'panic=abort', '-C', 'relocation-model=static',
            '-C', 'linker=rust-lld', '-C', 'linker-flavor=ld.lld', '-C', 'link-arg=-static',
            '-C', 'link-arg=--entry=_start', str(source), '-o', str(args.out.absolute()),
        ],
        check=True,
        cwd=ROOT,
        env=dict(os.environ, NV_RS_COMPAT_CONTROL_NODE=args.node),
        timeout=120,
    )
    print(args.out)


if __name__ == '__main__':
    main()
