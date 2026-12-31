#!/usr/bin/env python3
"""DMA lifetime checks for tools that load nvidia_rs.ko by path.

Unified Rust builds retain the PCI lease and DMA backing inside nvidia_rs itself. A live
claim pins the core and is visible on the retained_dma_claims driver attribute.

Split builds import symbols from nvidia_rs_dma_retention.ko and insmod resolves no dependencies, so the helper goes in
first. It can stay loaded across reloads of nvidia_rs, and it pins itself while it holds a retained PCI claim: a
GPU whose DMA was not confirmed stopped. A tool uses a helper that is already there, unloads only the one it
loaded itself, never forces it out, and does not give a GPU back to another driver while a claim is held.

As a command, for the shell tools: `dma_retention.py /sys/module/nvidia_rs_dma_retention [USER...]` prints state()
of the module in that directory. Any other output, or none, means that nothing is known.
"""
from collections.abc import Iterable
from pathlib import Path
import sys

NAME = "nvidia_rs_dma_retention"
SYSFS = Path("/sys")


def beside(core: Path) -> Path:
    """The helper module of the same build as `core` (nvidia_rs.ko)."""
    return core.with_name(f"{NAME}.ko")


def integrated(core: Path) -> bool:
    """Recognize the explicit .modinfo tag even on hosts without modinfo."""
    try:
        return b"nv_rs_dma_retention=integrated\0" in core.read_bytes()
    except FileNotFoundError:
        return False


def modules(core: Path) -> tuple[Path, ...]:
    """Required images, ordered for insmod."""
    return (core,) if integrated(core) else (beside(core), core)


def loaded(sysfs: Path = SYSFS) -> bool:
    return (sysfs / "module" / NAME).exists()


def state(module: Path = SYSFS / "module" / NAME, users: Iterable[str] = ()) -> str:
    """"free": not loaded, or without a claim. "retained": it holds a claim. "unknown": neither can be said.

    `users` are the modules that may use the helper now. Each takes one reference, and only a claim takes more. The
    count and the users cannot be read at once, so a count that changes meanwhile or any other user is "unknown".
    Before a GPU goes to another driver nvidia_rs is gone: leave `users` empty then and take nothing but "free"."""
    if not module.exists():
        return "free"
    try:
        references = int((module / "refcnt").read_text())
        holders = {holder.name for holder in (module / "holders").iterdir()}
        again = int((module / "refcnt").read_text())
    except (OSError, ValueError):
        return "unknown"
    if references != again or not holders <= set(users) or references < len(holders):
        return "unknown"
    return "retained" if references > len(holders) else "free"


def problem(module: Path = SYSFS / "module" / NAME, users: Iterable[str] = ()) -> str | None:
    """What speaks against giving a GPU to another driver, or None when state() is "free"."""
    found = state(module, users)
    return None if found == "free" else f"the state of {NAME} is {found}"


def load(core: Path, insmod, owned: list[str], sysfs: Path = SYSFS) -> None:
    """Load the helper, unless it is there, and then `core`.

    insmod(ko) is the tool's own command and raises when it fails. `owned` gets the name of each module that this
    call put in, and only of those: one that another process loads meanwhile makes insmod fail."""
    images = modules(core)
    if loaded(sysfs):
        if len(images) == 1 and (reason := problem(sysfs / "module" / NAME)):
            raise RuntimeError(f"cannot switch to integrated retention: {reason}")
        images = (core,)
    for ko in images:
        insmod(ko)
        owned.append(ko.stem)


def unload(owned: list[str], rmmod) -> bool:
    """Unload the modules in `owned`, the last one first, and take them off the list.

    rmmod(name) is the tool's own command and returns whether the module is gone. A module that stays ends this
    with False: it still uses the ones before it."""
    while owned:
        if not rmmod(owned[-1]):
            return False
        owned.pop()
    return True


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit(f"usage: {sys.argv[0]} /sys/module/{NAME} [USER...]")
    print(state(Path(sys.argv[1]), sys.argv[2:]))
