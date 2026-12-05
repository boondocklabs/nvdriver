"""Generate the DRM types omitted or made opaque by the kernel Rust bindings."""
import argparse
import re
import subprocess
from pathlib import Path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bindgen", required=True)
    parser.add_argument("--kernel-bindings", type=Path, required=True)
    parser.add_argument("--header", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--depfile", type=Path, required=True)
    parser.add_argument("flags", nargs=argparse.REMAINDER)
    options = parser.parse_args()

    existing = options.kernel_bindings.read_text()
    complete = set(re.findall(r"^pub (?:struct|type|enum|union) (\w+)", existing, re.MULTILINE))
    opaque = set(re.findall(r"^pub struct (drm_\w+) \{\s+(?:pub _address: u8|_unused: \[u8; 0\]),", existing, re.MULTILINE))
    complete -= opaque
    names = (
        "drm_framebuffer|drm_framebuffer_funcs|drm_framebuffer_cleanup|"
        "drm_framebuffer_init|drm_format_info_min_pitch|drm_helper_mode_fill_fb_struct"
    )
    cmd = [
        options.bindgen, str(options.header), "--use-core", "--ctypes-prefix", "kernel::ffi",
        "--no-doc-comments", "--no-layout-tests", "--no-rustfmt-bindings",
        "--rust-target", "1.85", "--rust-edition", "2024", "--wrap-unsafe-ops",
        "--allowlist-item", "^(" + names + ")$", "--depfile", str(options.depfile),
    ]
    complete = sorted(complete)
    for i in range(0, len(complete), 250):
        cmd += ["--blocklist-type", "^(" + "|".join(complete[i:i + 250]) + ")$"]
    cmd += ["-o", str(options.out), "--", *options.flags[1:]]
    return subprocess.run(cmd, check=False).returncode


if __name__ == "__main__":
    raise SystemExit(main())
