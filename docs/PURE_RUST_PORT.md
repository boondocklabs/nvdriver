# Native Rust driver port

## Target

Build the Debian 7.3.4 kernel and every nvdriver kernel module with Rust 1.100.0.
The target kernel release on Acer is `7.3.4+deb13-amd64-rust100`. The current
driver branch is `pure-rust`; it must remain local until publication is requested.

The existing `src/nvidia/` core already uses Rust 1.100.0. The new kernel must
provide a matching `kernel` crate so that the Linux-facing layer can use native
Rust PCI, misc device, DMA, DRM, workqueue, and synchronization APIs. Keep the
core and Linux-facing layer on this one compiler version.

## Upstream integration

### Tracking upstream merges

Use the second parent of each merge to identify the upstream commits
reviewed together. After fetching both remotes, run these commands to
find the shared commit, count pending commits and list the next batches
in upstream order.

```sh
git merge-base origin/pure-rust upstream/master
git rev-list --count origin/pure-rust..upstream/master
git log --reverse --first-parent --oneline origin/pure-rust..upstream/master
git log --first-parent --merges --format='%h %p %s' origin/pure-rust
```

Git tracks integration history. Keep unresolved behavior listed here or
in [stock divergences](STOCK_DIVERGENCES.md) after resolving conflicts.
A Rust port made ahead of the merge stays in the pending Git count until
its upstream commit becomes an ancestor.

| Upstream range (exclusive start) | Merge | Native coverage and open work |
| --- | --- | --- |
| `4720338e..6f41952c` | `67a54a3c` | R620 command translation, IRQ arming and DRM waits. **Partial** for `17fcd45e` (#1966). SD-99 tracks semaphore attachment, release on vblank and BAR1 revocation. |
| `6f41952c..1980a846` | `79aa4688` | Peer DMA topology policy, per-output AUX serialization and deferred hotplug refresh. Retained Rust PTIMER seeding, PDE0 batching, mapper queue status, Turing invalidation and L2 eviction. Build and offline checks passed. Hardware verification remains open. |
| `1980a846..e1e8e964` | `943d1c34` | GA10x context allocation, CE zeroing and sparse mappings, BAR1 pin revocation, flash InfoROM, pending MMU faults, group preemption and ioctl timing. See the tracefs scope below. |
| `e1e8e964..9eaa31cd` | `9d9450d4` | Head-scoped permissions, KMS ABI v6 connector routing, block reads for sparse mappings, Blackwell firmware admission, retired-page status and live VBIOS thermal policy. The guest verifies permission delegation and revocation. Physical output and thermal behavior remain unverified. |
| `9eaa31cd..6f7eae30` | `51f3898d` | R620 pageable fault service (H3), RM share lists, legacy share lookup and GP100 ACR image preparation. Mode 3 replay needs a hardware test. Device-private migration (H4) is separate. |
| `6f7eae30..21aa5184` | `92912ca5` | Native UVM procfs, sparse page-table retirement, NVOS32 reply pinning and rollback, RM status tracing, C9 scanout, ECC handling and the memory spill test guest. SD-1191 tracks the idle-channel approximation. See the test scope below. |
| `21aa5184..b7d6d642` | `27b00c23` | Pascal RI InfoROM, GV100 retired pages and clock records, GSP engine and RC queries, sparse unmap, BAR1 placement, ACR unload retention, nested control capture, matched desktop modules and HMM teardown. SD-269 tracks unconfirmed invalidation. |
| `b7d6d642..4144b11c` | `e4942aff` | H4 placement, Ampere copy engine selection, VBIOS boost and ECC, PCIe counters, legacy VRAM checks, GV100 power and fan controls. SD-114 tracks incomplete eviction. |
| `4144b11c..5487da0e` | `b4f206da` | Turing migration push, external sysmem L2 eviction, interruptible UVM lock escalation, mapping release and per-owner deferred flushes. See SD-92 for retry behavior. |
| `5487da0e..db197c32` | `163e73c1` | 620 UVM layouts, GSP sleep self-test, suspend-to-idle policy, GP100 cold POST, GV100 fan handoff and voltage invalidation, Maxwell thermal limits, DisplayPort audio and Fedora packaging. |
| `db197c32..0b73bf0a` | `075d1d4e` | Per-tree managed unmaps, CPU migration and HMM root retirement, R620 replay, UVM channel serialization, system sleep admission, lost GSP sessions, scanout retention, per-context MMU faults and GV100 power. See SD-39, SD-73 and SD-172 through SD-175. |
| `0b73bf0a..b038e3c9` | `f0482486` | GP104 and GP106 LS-PMU power polling and recovery, GA10x page-table flush and BAR1 writes, RUSD memory sections, GV100 NVLink and power, VBIOS clocks and branding, memory budgets, profile firmware, DRM master close, EDID and the Rust offscreen Vulkan probe. See SD-162 through SD-165. |
| `b038e3c9..591b93b2` | `dc95f817` | Sleep VRAM save and restore, BAR access pause and loss, stopped HMM roots, GP100 and Maxwell clock samples, GV100 fan and ECC, GSP quarantine, display pushbuffer detach, GEM flags and the 580 smoke controls. Valid vblank semaphore enable still requires a hardware backend. See SD-98, SD-168, SD-170, SD-182 and SD-190. |
| `591b93b2..51b3ecd1` | `5b67cfe7` | ECC publication and retirement, VBIOS thermal channels, live utilisation, P100 engine eligibility, GSP contention and reclaim accounting, UVM retirement, fbdev and HDMI audio. Host scanout requires a coherent contiguous DMA interval. The Rust adapter counts only its shrinker-backed WB pool as reclaimable. |
| `51b3ecd1..83fa68c4` | `83d6eccd` | GP100 firmware validation, GP102 events, GV100 power, HMM invalidation, mapped memory reporting, deferred faults, GPU retirement, UVM device registration, vblank semaphores, CRC and guest page batching. See SD-73, SD-99 and SD-243. |
| `83fa68c4..f2521cc6` | through `f2521cc6` | Channel group copies and private preemption state, GV100 HBM recovery and GR methods, GP104 memory decoding, R620 EDID selection, primary window pitch limits, pitch-linear surface registration, GLX acceptance and benchmark pairing. See SD-3312. |

Build the main module and UVM bridge together with `make uvm-bridge TARGET_STOCK_ABI=620`
for the 620 layouts. The default is 580. A versioned export passes a single
channel instance record between the modules. An ABI mismatch prevents the
bridge from registering callbacks. The allocation, dump and free operations for
access bits use the driver's registry and GSP session. Both bridge builds
resolve all 83 internal imports. The 580 export checks used stock 580.178.04
on a kernel without module versioning. The 620 check covered layout, imports
and exports. Live stock UVM client testing remains open for both layouts.

The teardown fix in `8182bf30` includes the later fork-safety correction
from `39fd9087`. Both commits are in the merge history. An active GPU
must acknowledge invalidation. While a GPU is ending, all trees share
a flush and the driver retains the backing for unconfirmed translations.
Device-private migration is opt-in. Hardware testing remains open.

### Display and memory test scope

The native C9 checks distinguish a resolved VRAM offset of zero from an
unresolved import. A modeset leaves CRC capture disarmed to avoid writing
past the notifier. Physical C9 scanout remains unverified. The Rust host
tests cover fence handoff and cancellation, current RM allocation flags,
static BAR1 rollback, and status reporting. Six tests for legacy C adapters
do not run in this tree. The old tests also cover concurrent close and
reopen, lazy context DMA setup and dynamic BAR1 revocation. The standalone
modeset path still requires a mapped BAR1 address and lacks the dynamic
window fallback and revocation lifecycle. Keep this separate from the RM
dynamic mapping tests. The SD-99 implementation supports pinned system
pages and existing static BAR1 mappings. It drains pending semaphore writes
on disable and blocks BAR1 writes at device removal.

The GP100 EDU profile exercises a software register model, including the
first open and failure cleanup. It provides no evidence of physical GPU
parity. The SR-IOV tests exercise Rust PCI policy with a simulated config
space. The native driver still lacks the optional ftrace hook for exposing
a hidden SR-IOV capability.

The IOCTL capture shim recognizes the R580 48-byte class 0x40 allocation
with no explicit parameter size. It also records nested RM control lists
after checking the layout and R580 or R620 limits. The field report collector preserves
the branch's redaction and output handling. The user-space scanout and
connector utilities follow the upstream toolchain.

The Linux 7.3 module and CPU-only trace guest pass the native checks.
The separate EDU test module passes its object checks with a maximum
stack frame of 984 bytes. It detects runtime paging depth and uses the
same write-combining policy as the native module. The CPU-only QEMU runs
with and without Intel IOMMU passed 224 kernel assertions per interrupt
mode and 457 MSI and 473 INTx userspace checks. These runs exercise the
EDU fixture and memory spill. They do not test physical GPU DMA or clocks.

### Native trace events

The driver exposes the `nvidia_rs` tracefs system when event tracing is
configured. Use `trace-cmd record -e nvidia_rs` to capture `rm_op`,
`kms_flip`, `semsurf` and `fail`. The RM event uses the final status
after nested copies and includes errors suppressed from runtime logging.
KMS operations version 5 returns a read error separately from the semaphore
value. A timeout records a busy RM lock as `-EBUSY`.

Run `KERNEL_OUTPUT=/path/to/build bash tests/vm/trace_events/run.sh` on
the Linux build host after building the modules. The isolated QEMU guest
uses a real failed RM control call and a synthetic Rust display producer.
It verifies filtering, the four payloads and event removal on unload.
A second client opens the virtual modeset device, grants a subset of its
display permissions and checks the effect of revocation. Cursor-off and
disabled LUT operations have host packet tests. Active image and LUT
surface binding still return `ENODEV`, matching upstream at `949aab19`.
Direct perf and BPF attachments from upstream `ee093b96` remain open.
The failure event selects fixed module and operation names in Rust.
`wait_arm` and `wait_on` preserve both full fence contexts and the input
sequence number. Trace context currently reports IRQ
state and preempt depth, omitting reschedule and migration-disable flags.
Live GPU fence and scanout timing still need hardware verification.

### GV100 control and pageable memory

The integration through upstream `202f2b44` is partial. The latest ports
include the GP104 light-secure PMU startup helper and checked BAR2 ranges. GV100 uses Rust
runtime hooks for fan startup, clock event reasons, HBM temperature and
power capping. The worker can switch between 200 ms and 50 ms polling.
The board's fan policy is enabled by default. The optional power balance
setup remains off. The offline PMU tests use simulated replies.

The R620 fault worker resolves a system page with RM and UVM unlocked.
It pins the originating mm and rechecks the fault ticket and active tree
under both locks before publication. Each tree retains its own Linux
interval subscriptions independently of the reusable fault queue. The
notifier clears affected GPU entries and waits for a confirmed invalidate
before releasing DMA mappings. Window loss blocks further register access.
Tree retirement transfers the subscriptions to a worker that removes
notifiers outside the driver locks.

The migration worker can distinguish RAM from a local device PFN using
registered pagemap ranges. It asks Linux to fault a remote GPU page back
to RAM. The local path holds a page reference through GPU invalidation.
A CPU fault retires aliases by PFN across trees before isolation and
rechecks them under RM and UVM before the copy. An unconfirmed invalidate
keeps its backing pinned. No driver lock is taken in the interval callback.

Device-private destinations carry a reserved slot from a 2 MiB RM root.
The pagemap owns the PCI lease until Linux drains the page callbacks.
The folio callback returns the slot. The allocator checks GPU generation
before DMA submission and root release. Fork-shared and special VMAs stay
in RAM. Live eviction uses Linux range migration and retries busy slots.
A failed copy restores the source. A timeout retains the DMA endpoints
until the GPU stops.

R620 fault handling defaults to off. Mode 2 cancels faults. With
`uvm_kchan=1 uvm_r620_faults=3`, a ready replay channel and a direct
MMIO flush path allow HMM faults on a supported 4 KiB kernel. UVM checks
the profile and module switches as well as the individual GPU. Range
reuse retires overlapping mappings and invalidates old tickets. A failed
flush prevents reuse. With `uvm_hmm_migration=1` the fault worker attempts
device-private placement for eligible pages. It walks the result again
before publishing the GPU mapping. File close and GPU removal attempt
eviction. Device memory still held by the GPU stays reserved until DMA
stop is confirmed. See SD-114 for recovery limits. The standalone
migration ioctl, fault replay and hardware recovery require separate
verification. The AD102 logs in `reports/hmm-rea` are upstream evidence.

The merge from upstream `c777e5cc` adds the Blackwell core updates, EDID
parsing and validation, NVKMS state tables, and 44 Stage 2 Rust FFI exports.
Standalone NVKMS commands 40 through 42 and DRM grant/revoke now share the
Rust permission registry through `kernel-open/nvidia-modeset/nvkms_permissions_native.rs`.
The DRM module uses `nv_rs_kms_get_ops_v2` for the expanded table, including
the issuer cleanup callback. An older module paired with one of the new
modules fails symbol resolution instead of using the wrong table layout.

Standalone NVKMS now advertises display heads, returns connector metadata
from QUERY_DISP and delivers one-shot vblank notifications to pollable event
descriptors. DRM and NVKMS share one Rust KMS session per GPU. Freeing an
NVKMS device cancels that device's waiters under the vblank delivery lock.
The virtual guest verifies notification, clear, rearm, failed-reply rollback
and independent waiter lifetime across device close. Unicast descriptors
accept event ioctls and cannot own display devices that pin other events.
The Acer RTX 2060 passthrough guest reported four heads and eight connectors
and unloaded cleanly. After DRM accepted a modeset on head 0, the NVKMS
event poll timed out and the guest recorded zero display interrupts.

Standalone NVKMS commands 3 through 6 now return connector and display
metadata through `kernel-open/nvidia-modeset/nvkms_queries_native.rs`.
The backend snapshots connector handles at allocation and refreshes them
during QUERY_DISP. The desktop guest checks connector-to-display mapping,
EDID overrides, invalid EDIDs, and disconnected replies. The original
handlers are in `kernel-open/nvidia-modeset/nvidia_rs_modeset.c` at
`c777e5cc`.

Standalone NVKMS commands 7 and 8 now enumerate EDID timings and validate
explicit timings through `kernel-open/nvidia-modeset/nvkms_modes_native.rs`.
They apply the 580 sync, stereo and DSC constraints and return native 580
timing replies. A standalone comparison matched the upstream C constraint
checks and timing bytes across 8,192 synthetic modes. The desktop guest
checks indexed and explicit validation, rejected constraints, end-of-list
and reply faults. SET_MODE checks owner
and delegated permissions before returning `EOPNOTSUPP` for an authorized
request, matching the C handler's current behavior.

Standalone NVKMS commands 10 through 16 and 43 now use
`kernel-open/nvidia-modeset/nvkms_display_controls_native.rs`. Cursor
movement requires exclusive ownership and shares the DRM CursorImm
register sequence. FLIP checks the 580 request and delegated permissions
before returning `EOPNOTSUPP`. CRC replies mark all hardware sources
unsupported, as the C handler did. The virtual desktop guest covers
cursor ownership, flipping-only grants, display interest, CRC replies
and unsupported LUT and cursor-image requests. A mocked MMIO comparison
matched the C CursorImm status and register sequence across 512 cases.
The Acer RTX 2060 passthrough guest reported four heads and eight
connectors, rejected a cursor move from a non-owner, accepted the
owner's CursorImm move, and unloaded the driver cleanly.

Standalone NVKMS commands 22 through 27 now use
`kernel-open/nvidia-modeset/nvkms_attributes_native.rs`. They return 580
attribute values and valid-value replies, derive DigitalSignal from the
connector snapshot, and preserve upstream's read-only and unsupported
write statuses. A standalone comparison matched 2,560 valid-value
replies against C. The virtual guest checks signed ranges, Boolean
metadata, denied writes, reply faults, and command 64's acknowledgement.
The remaining unsupported display controls validate their request prefixes
and display or head handles before returning `EOPNOTSUPP`. The RTX 2060
passthrough guest reported DigitalSignal as TMDS for two connectors and
DisplayPort for six. The display modules unloaded cleanly.

Standalone NVKMS commands 44 through 53 now use the Rust FIFO and
swap-group registries through
`kernel-open/nvidia-modeset/nvkms_groups_native.rs`. Failed allocation
replies release the group slot. Failed grant publication leaves the
descriptor fresh, and failed acquisition replies restore the one-shot
grant for retry. Ownership release invalidates the device's groups and
grants. The virtual desktop guest fills all 32 group slots after a copy
fault and verifies grant retry, consumption, and cleanup. Deferred FIFO
registration, group membership synchronization, and clip enforcement
return upstream's unsupported status after validation. Acer's RTX 2060
passthrough guest allocated a group on head 3, acquired it on a second
file, released both handles, and unloaded the driver cleanly.

The remaining Stage 2 port includes NVKMS mode commits, flips and other
control handlers in `kernel-open/nvidia-modeset/`, the DRM modifier, dma-buf,
CRC and atomic changes in `kernel-open/nvidia-drm/`, and extended
coverage in `tools/desktop_drm_smoke.rs`. The corresponding C changes are
available at `c777e5cc` in `kernel-open/nvidia-modeset/nvidia_rs_modeset.c`,
`kernel-open/nvidia-drm/nvidia_rs_drm.c`, and `tools/desktop_drm_smoke.c`.

The merge from upstream `f3838d69` brings in its Rust core and updates the
native ABI callers. The native target also adopts the upstream RMAPI prepare
fast path, GPU-specific DMA width, retained Devinit DMA cleanup, BAR1 zeroing,
and DRM PRIME scanout checks.

The Acer build now uses native Rust for upstream RM/UVM VRAM dma-buf exports
and the additional 580 NVKMS ioctl handlers.

| Path | Native Rust implementation | Upstream C at `f3838d69` |
| --- | --- | --- |
| VRAM dma-buf backing, mmap faults, peer mappings and revocation | `kernel-open/nvidia/dmabuf_vram_native.rs`, with shared layouts in `kernel-open/nvidia/dmabuf_vram_abi.rs` | `kernel-open/nvidia/dmabuf_p2p.c` |
| RM handle and CUDA VA export ioctls | `kernel-open/nvidia/rmapi_dmabuf.rs`, dispatched by `rmapi_ioctl_native.rs` and `uvm_device_native.rs` in the same directory | `kernel-open/nvidia/rmapi_node.c` and `kernel-open/nvidia/uvm_node.c` |
| Standalone NVKMS control handlers | `kernel-open/nvidia-modeset/nvkms_controls_native.rs`, dispatched by `nvkms_device_native.rs` in the same directory, with existing validators in `src/nvidia/kernel/modeset_ffi.rs` and `src/nvidia/src/nvkms/mod.rs` | `kernel-open/nvidia-modeset/nvidia_rs_modeset.c` |

The NVKMS port copies the upstream wire prefixes, validates inputs, checks
per-file handles and file descriptors, and preserves the standalone headless
return codes. The underlying C handlers also lacked backends for these control
operations. The existing DRM KMS backend is separate.

Validation on Acer used the RTX 2060 passed through to the Debian 7.3.4
Rust 1.100.0 guest. The CUDA VA test, now in
`tools/cuda_dmabuf_uvm_export_test.rs`, verified full and partial VRAM maps, data in both directions, fd rollback on
a failed reply, and backing retention after a CUDA free. The RM smoke test
in `tests/hardware/rm_vram_dmabuf_smoke.py` verified a 4 MiB export assembled
from two RM handles. Unbinding the GPU inside the guest with a live mapping
revoked it and produced SIGBUS on the next access. No peer PCIe importer was
attached for these tests.

`tests/hardware/nvkms_controls_smoke.py` exercised NVKMS wire validation and
return codes. The same guest also passed DRM GEM mapping and a 1920×1080
atomic test-only modeset and unloaded cleanly. Physical scanout was outside
this test.

On x86-64 with SPARSEMEM_VMEMMAP, `kernel-open/nvidia/uvm_page_native.rs`
also replaces the `uvm_node.c` page primitives in kernels built with
DEBUG_PAGE_REF, DEBUG_VM, or DEBUG_VIRTUAL. It uses Linux's page-ref
tracepoints, reference sanity checks, and checked address translation.
The current main-module Kbuild uses the native module sources. A disposable
Acer guest with all three options enabled verified page-reference
increments and decrements in tracefs and passed the CUDA VRAM dma-buf suite
with the RTX 2060 passed through.

The opt-in Tegra194 GV11B bus driver is in
`kernel-open/nvidia/platform_driver_native.rs`. It maps the device-tree
register resources, negotiates the DMA mask, manages runtime PM, clocks and
reset, checks the chip identity, and publishes synthetic RMAPI BDF
`ffff:00:00.0`. The shared RMAPI slot code in `rmapi_pci_node.rs` handles
registration and removal. `rmapi_platform_mmap.rs` faults in register pages
and revokes live mappings before the platform driver releases power.
Before the Rust port, the platform code lived in
`kernel-open/nvidia/platform_driver.c` and the mapping code lived in
`kernel-open/nvidia/rmapi_plat_io.h`. The host fixture in
`tests/platform-mock` exercises the native driver and mapping code, including
power rollback, VMA forks, revocation, and file release.
The platform driver is enabled with `tegra_gv11b=1` and has no autoload alias.

The ARM64 main driver object cross-linked against Linux 7.3 with Tegra and
Rust enabled. Acer's QEMU register fixture exercised opt-in binding, RMAPI
enumeration, BAR0 reads, the disabled and invalid-identity cases, and SIGBUS
on a live BAR mapping after removal. Physical Tegra clocks, resets, interrupts
and GPU execution still need silicon validation.

## Current boundary

The main driver, standalone NVKMS module, and standalone DRM module build
from their native Rust sources. The superseded C entry points and adapters
are available in the branch history. The clock parity fixture now compares
the native Rust clock adapter against the original NVIDIA time conversion.
The parity ledger reads the active Rust RMAPI escape and procfs handlers.

The nine standalone GV100 binding evaluators are now
`tools/gpu_gv100_*eval.rs`, with the original selectors shared under
`tools/gv100_eval/`. Compile each with the pinned toolchain using
`rustc --edition 2024 -O <source> -o <binary>`. Numeric RM function IDs
represent the original vtable entries. The C evaluators and the source
digests quoted by the historical validation reports are available at
`49e06910`. All nine reports matched in Acer's KVM guest. Host comparisons
also covered every 16-bit chip selector for each of the twelve selector
functions, with representative RM variants and chip flags.

The 66 host RMAPI fixtures use the Rust request decoder shared by the diagnostic
and RMAPI ioctl entry points. They exercise one-level transfer envelopes,
nested copies, file ownership, and the version handshake.

The EDU guest module also builds entirely from Rust. Its PCI probe is in
`tests/vm/edu_probe.rs`, GPU ownership and teardown tests are in
`tests/vm/edu_gpu_lifetime.rs`, and interrupt-context checks are in
`tests/vm/edu_scheduling.rs`. These checks previously lived in
`tests/vm/edu_adapter_test.c`.

The freestanding i386 RM control probe is in
`tests/oracles/compat32-client.rs`, replacing `tests/oracles/compat32-client.c`.
The existing `tools/build_compat32_probe.py` entry point uses the
`i686-unknown-linux-gnu` Rust target and the toolchain’s bundled linker.
The old and new binaries passed the same five software control cases in
Acer’s MSI and INTx guests, both with and without a translating IOMMU.

The host registry suites run the production registry code from
`kernel-open/nvidia/registry_native.rs` with a Rust allocation and failure
injection fixture in `tests/registry/host.rs`. The former C registry adapter
and its host wrappers were removed. Rust fixtures in `tests/software-manager/`,
`tests/thread-state/`, and `tests/dma-mock/` now provide the software-manager
lock, thread identity, clock strap and timer MMIO, and GPU registry lock.
The DMA, clock, timer, ROM and system-memory host suites link the driver’s
Rust DMA implementation in `kernel-open/nvidia/dma_native.rs`. Their simulator
implements PCI references and mask negotiation in `tests/dma-mock/pci.rs` and
coherent memory, barriers, injected failures and device writes in
`tests/dma-mock/coherent.rs`. The former C DMA adapter and direct test were
removed. Rust fixtures in `tests/dma-mock/registers.rs` and
`tests/dma-mock/vram_model.rs` model register order, BAR2 and VRAM windows,
and MMIO faults. `tests/dma-mock/rom_host.rs` supplies ROM images and fault
injection to the native Rust ROM buffer adapter.

The host system-memory ABI tests generate their Rust callers from
`kernel-open/nvidia/system_memory_bridge.h`. They exercise the wire buffers,
ready and unready allocations, pin lifetimes, failed closes, and cleanup
through both simulated and production GPU leases. The file cleanup fixture
exercises the diagnostic driver's Rust retry policy, including the retained
module reference and the queue's join of the finishing worker.

The host IRQ fixture drives the production Rust adapter through a simulated
PCI core and interrupt lines. Its 23 cases exercise partial registration
unwind, MSI-X/MSI/INTx fallback, masking errors, and failed closes. During
unload, a failed close with no available module pin disables the MSI/MSI-X
vectors or the device's PCI INTx source and synchronizes its handlers.

On Acer, the main, DRM, modeset, and peermem modules have Rust
implementations for all 29 of their original C build inputs.

The optional stock-module compatibility bridges are built separately
and are outside the standalone input count. On Acer, the modeset bridge
uses a Rust RM operation table and exports `nvidia_get_rm_ops` from a
single Rust object. A QEMU guest exercised the stock ABI with a test
caller, including version checks, stack handling, GPU enumeration, and
clean unload. The UVM bridge uses a single Rust object for its 81 stock
UVM exports and `nv_vma_start_write`. Bindgen reads the existing ABI header
to type-check the Rust entry points. A QEMU fixture exercised both the C
and Rust builds for session creation and destruction, callback registration,
VMA write locking, and error handling for allocation, channel, and fault
requests. An emulated RM provider exercised positive three-page OS backing
and USERD/GPFIFO allocation and cleanup through both builds. On Acer's
RTX 2060, the stock-compatibility GPU registry returns `0x12` with either
build. Both bridges load and unload, and the standalone CUDA and managed
memory tests pass in the same VFIO guest.

On Acer's kernel, all six modules link without driver-owned C objects.
On ARM64, the native PCI and scheduling adapters and both compatibility
bridges also build from Rust. The UVM page primitives use Rust on ARM64
with SPARSEMEM_VMEMMAP, including configurations with KASAN memory tagging. An ARM64 QEMU guest loaded the main module and both bridges,
verified page allocation, address translation, refcounts, stores and
interrupt-context detection, and unloaded the modules cleanly. A DRM-enabled
ARM64 guest also loaded all six driver modules, registered the virtual DRM
device and completed the RMAPI version ioctl. A hardware-tagged KASAN
guest verified that the UVM page pointer matched the hardware allocation
tag, with physical-address translation, refcounts and writes checked and
no KASAN report. The software-tagged configuration also compiled the Rust
UVM and RMAPI objects.

ARM64 with the same memory configuration uses the Rust RMAPI control node,
system-memory and mmap adapters. The original C implementation lives in
`kernel-open/nvidia/rmapi_node.c`. The main driver builds with
the native Rust RMAPI, PCI, scheduling and UVM page adapters on its
supported x86-64 and ARM64 kernels.
On Rust kernels with DWARF-based module versioning, both bridges use their
Rust implementations and derive export CRCs from the stock C ABI headers.
An x86-64 QEMU guest loaded both bridges and two consumer modules built
against the original bridge CRCs, covering all 83 exports.

The peermem companion now builds as a native Rust kernel module on the Rust 1.100 kernel. Its two exported BAR1 symbols and load-time peer_mem_enable parameter are retained. Linux 7.3 Rust module parameters have permission 0, so the previous read-only sysfs parameter (0444) is not exposed.

The main module now links a native Rust clock adapter in place of the C clock object. The C source remains only as an offline comparison fixture; the QEMU guest module now links the native Rust clock object. The three exported clock functions keep the same ABI, including jiffy tick resolution and wall-clock truncation.

ROM source and cache storage use the kernel Rust KVmalloc allocator with zero initialization and the prior u32 size limit. The Acer guest and host ROM suites exercise the same Rust allocation boundary. The host suite injects allocation failures and serves scripted ROM images.

The UVM interface export shim has been removed. A Rust object now emits the Linux export records for all 81 existing Rust-core UVM functions; the exported name set matches the former C object exactly.

The main module modeset export adapter is now Rust. It preserves all 55 exported names, and its coherent DMA ownership uses a Rust KBox handle, held PCI reference, and kernel DMA bindings. The QEMU guest exercises size rejection, zeroed allocation, page alignment, and release with and without IOMMU.

GPUDirect BAR1 P2P page-table metadata is now owned by a native Rust kernel object. The three exported page-table symbols are preserved. The mainline dma-buf exporter and callbacks now use a native Rust object, and the former GPUDirect C source is removed. QEMU verifies BAR1 range checks, page metadata, dma-buf export and release against a controlled PCI resource with and without IOMMU. QEMU also exercises importer attach, map, unmap, and detach on the emulated PCI resource; a live GPU and peer device remain unverified.

The software manager mutex and owner tracking now live in a native kernel Rust object. Module initialization pins the global mutex before manager access, and the QEMU guest links the same object for its software manager tests. The software-manager host tests use a Rust mutex fixture.

Clock-store CPU buffers now use a native Rust KVmalloc owner with zero initialization and the same process-context requirement. The QEMU guest links that Rust object. The host clock tests inject allocation and release failures from Rust.

The current-thread snapshot and CPU count adapter now use kernel Rust task and CPU APIs. Process snapshots pin CPU migration across the PID and CPU read; interrupt snapshots use thread ID zero. The QEMU guest uses this Rust object in its interrupt test.

The first migrated boundary is `nv_rs_copy_owned`: the Rust owner transfer
copies `MaybeUninit<u8>` bytewise, and `nvidia/memory_copy.o` is no longer
linked into `nvidia_rs.ko`. The host owner-transfer tests use the Rust copy.

Thread registry storage, IRQ state preservation, and task references now use a native Rust object. The QEMU guest exercises the same registry adapter as the production module.

ACPI ROM reads now use native Rust for PCI reference ownership, firmware evaluation, result validation and output cleanup. The guest covers rejected requests and a PCI device without an ACPI ROM method. The previous C source remains a host test fixture.

The ordered event workqueue now has a native Rust owner and one message per enqueue. Shutdown waits for live owners and flushes the queue before releasing callback payloads. The guest uses the production Rust event object.

Registry snapshots, typed values, and option parsing now use native Rust. The
driver preserves both global parameter names, per-device MSI options, and
read-only sysfs permissions. QEMU exercises both global names, numeric
truncation, duplicate and malformed keys, and raw string reads. The host
fixtures exercise the same registry implementation.

The GSP Linux services now use Rust for module options, logging, clocks, PCI
configuration and system information, and ACPI result decoding. QEMU exercises
the PCI wire fields, clock selectors, ACPI buffer bounds, and writable
route-trace parameter.

The coherent PCI DMA adapter now uses Rust for leases, token and slot
ownership, mapping validation, and the Linux DMA barriers. QEMU checks live-slot
close, duplicate mapping, mapped release, and zero-filled coherent memory. The
prior C adapter remains an offline host fixture.

The PCI IRQ adapter now uses Rust for vector admission, handler registration,
HAL binding, and shutdown. QEMU covers MSI and INTx and verifies that failed
unmask and mask callbacks retain interrupt delivery until a later clean close.
The MSI-X timeout warning uses the kernel's shared printk rate limit, and the
former C adapter remains an offline test fixture.

The nano timer now uses Rust for both high resolution and jiffy timers. Its
IRQ-safe state lock prevents rearming during synchronous cancellation, and
destruction joins the callback before releasing its owner. QEMU runs the native
high resolution timer and the jiffy-based deferred event tests.

UVM's coherent page and fault ring allocation, device references, and zeroed
CPU storage now use kernel Rust.

The UVM character device now registers and handles file lifetime, native and
compat ioctls, user copies, mmap, and VMA close in Rust. The deferred-free
and replayable-fault workers also use kernel Rust, including work item setup,
delayed polling, and shutdown. The workers share the UVM lock with the
character device and acquire RMAPI before UVM. The CPU DMA ledger lock, DMA
map and unmap, and device detach now use Rust. QEMU exercises a
cached mapping, GPU detach, remapping, and CPU teardown in both IRQ modes with
and without IOMMU translation.

ROM firmware backing now uses native Rust for its PCI DMA lease, contiguous
page allocation, cache-mode verification, DMA and CPU mapping ownership, and
cleanup. The existing UVM page translation and reference helpers are shared
with this path. The EDU guest links the Rust implementation and observes real
PFNs and page-table entries, reads back the firmware over DMA, and injects a
write-back restore failure to verify that the pages stay owned until retry.
The former ROM firmware C adapter remains for the host comparison fixture.

The x86-64 build now supplies the scheduling ABI in Rust. It reads the
current CPU's preemption counter and interrupt flags, uses the kernel busy-delay
primitives, and sleeps via `schedule_timeout_interruptible(1)`. The EDU guest
compares the exported context bits with Linux's predicates in process context,
with local IRQs disabled, with bottom halves disabled, with preemption disabled,
and in a hard IRQ. Other architectures retain the C adapter.

Acer's x86-64 SPARSEMEM_VMEMMAP build now uses Rust for UVM and ROM
direct-map translation, page allocation, VMA insertion, page-table stores, and
DMA page references. A compound tail maps as the requested page while the
reference is held on its head folio. The EDU guest compares physical addresses
and references against Linux and verifies zeroing and single-width writes.
Other memory models and page-debug configurations retain the Linux C adapter.

The main module's initialization and exit now run in native Rust. The control
node keeps the `0600` device permissions, the existing module parameters and
native/compat ioctl ABI, and file-before-device locking. Failed file closes
continue to retain the file state and one module reference across retries.
Module exit joins the ordered cleanup queue before freeing shared state.

The hwmon adapter now registers the standard sensor channels and the five
clock, utilization, and P-state attributes from Rust. The writable
`hwmon_poll_ms` setting keeps its passive mode and bounded cooldown.
The per-GPU cache retains newer mirrored telemetry when an active poll races
with it. Unregistration waits for active sysfs readers before reusing its slot.
The EDU guest checks the sysfs names, units, missing-data errors, cooldown, and
stale and fresh poll results through the same Rust implementation.

The PCI driver now registers from Rust, preserving the load-time BDF
selection and display class/device admission policy. A Rust probe lease covers
early BAR and owner-creation failures. Successful probe transfers the lease
to the GPU owner and gives RMAPI its separate reference. The native callback
tables cover system and runtime power management, shutdown and PCIe AER.
The driver still registers without PCI module aliases.

The x86-64 PCI adapter now uses Rust for lease references, PCI and runtime
power ownership, streaming and coherent DMA mask policy, BAR apertures, ReBAR,
and serialized and interrupt-context MMIO. It also supplies the GSP task-size,
PCI domain, and primary-display queries. The EDU guest links the native
adapter and checks BAR metadata, PCI configuration errors, runtime PM reference
counts, DMA, and IRQ behavior. The host ReBAR fixture now runs the production
policy in `kernel-open/nvidia/pci_rebar_native.rs`, including both Linux resize
helper signatures, primary-display and framebuffer guards, fallback, and
rollback. The PCI lifetime and FIFO fixtures also run the native adapter.
They cover failed probe cleanup, deferred DMA drain and rebind, foreign-device
configuration, per-owner IRQ locks, FIFO deadlines, and PMU mailbox traffic.

The ROM firmware and ACPI fixtures now use `rom_fw_native.rs` and
`rom_acpi_native.rs`. They exercise the production descriptor and DMA ownership
rules, cache restoration and retry, and ACPI output cleanup through a Rust host
model.

The freestanding modeset bridge uses the same Rust operation table on x86-64
and little-endian arm64 kernels with `.export_symbol` records and compatible
instrumentation. It uses the pinned Rust toolchain's `x86_64-unknown-none`
or `aarch64-unknown-none-softfloat` target and follows arm64 PAC and BTI
settings. The freestanding bridge also supports Clang KCFI with either
integer encoding. An x86-64 KVM guest built with each encoding loaded the
Rust module, checked all seven callback types against a C caller, and
unloaded it cleanly. Another x86-64 guest repeated that check with FineIBT
active. Rust and Clang emitted matching type IDs for the
ARM64 build. An ARM64 QEMU guest with static shadow call stacks also
loaded the Rust bridge, exercised all seven callbacks, and unloaded it.
Kbuild derives the stock `nvidia_get_rm_ops` CRC from the ABI
declarations with genksyms or gendwarfksyms. The modeset build requires
a recognized kernel export format and instrumentation configuration.

On big-endian ARM64, the freestanding modeset and UVM bridges use
`aarch64_be-unknown-none-softfloat`. Kbuild compiles `core` and
`compiler_builtins` from the pinned toolchain's `rust-src` component.
UVM converts little-endian MMIO values at the device access. On Acer,
a big-endian Linux 6.6 guest matched the C bridges' 83 export CRCs
and exercised all seven modeset callbacks, UVM VMA locking, deferred
polling, register reads and writes, and clean module unloads. Linux 5.15
enables Clang LTO only on little-endian ARM64, which limits its legacy
cross-DSO CFI to little-endian kernels.

The Rust modeset bridge also supports Clang cross-DSO CFI on
little-endian ARM64 kernels with the Linux 5.15 CFI flags.
Its page-aligned check matches each Clang C ABI type ID to the exact entry
address, and Kbuild rejects ARM64 indirect branch instructions in the
bridge object. On Acer, Linux 5.15.222 built with Clang 22 and CFI shadow
enabled accepted all seven callbacks and unloaded the module. A separate
guest rejected the `free_stack` type ID paired with `alloc_stack`'s address.
The Rust UVM bridge uses the same enforcing cross-DSO CFI entry on
qualifying ARM64 kernels. Its timer calls Linux directly through a Rust
callback with its own checked address. The ISR trampoline asks the
kernel to check the exact stock UUID callback signature before invoking
it. Kbuild permits only the trampoline's indirect branch. The Acer
5.15 guest checked all 81 exported function addresses, ran the deferred
worker and stock-style ISR, and unloaded the module. Separate guests
rejected a mismatched incoming type and a mismatched ISR signature.
Both bridges align their CFI entry to the kernel page size. Acer's
16 KiB permissive guest validated the callbacks, warned and returned
for a typed mismatch, and unloaded both modules. A null diagnostic
still produced Clang's BRK trap. The 64 KiB enforcing guest validated
the callbacks and panicked on the same typed mismatch.
The 4 KiB guest also passed with pointer authentication, branch target
identification and static shadow call stacks enabled together. Both
bridges unloaded cleanly, and separate guest runs rejected wrong
incoming types and wrong outgoing ISR signatures. The UVM trampoline
preserves the signed return address and the shadow stack around the
kernel's check and ISR call.

Android 5.15 ARM64 can use cross-DSO CFI with dynamic shadow call stacks.
The Rust UVM trampoline describes its return-address signing and
authentication in unwind records so the module loader can patch both
instructions into shadow-stack operations. Acer guests built from
`android14-5.15.189_r00` checked the loaded trampoline in PAC and
shadow-stack modes, exercised the seven modeset callbacks and 81 UVM
export types, and unloaded both bridges. With module versioning enabled,
both bridges matched all 82 C export CRCs. The enforcing guest rejected
an incoming UVM type mismatch and a wrong ISR signature in separate boots.

The freestanding UVM bridge initializes Linux RT mutexes using the split
API on 7.3 and the base mutex plus lock-class initializer on 6.12. Acer
KVM guests exercised the C and Rust bridges on both RT kernels and on
7.3 RT with lockdep. The builds matched all 82 exports, and both bridges
passed the VMA, deferred polling, and module unload checks. An ARM64
Linux 5.15.222-rt104 guest combined the older RT mutex API with
cross-DSO CFI, lockdep, and module versioning. The Rust UVM bridge
matched the 81 C export CRCs, exercised deferred polling and teardown,
and rejected both an incoming type mismatch and an ISR signature mismatch.

On Linux 5.10 RT, Rust initializes the inner `rt_mutex` and the outer
mutex with separate lockdep keys. The freestanding bridges also use the
older `printk` export on that kernel. Acer booted upstream
Linux 5.10.216-rt108 ARM64 guests with and without lockdep. The C,
mixed, and Rust UVM bridges matched all 81 export CRCs and passed
deferred polling and unload. The Linux 6.12 and 7.3 RT guest regressions
also passed.

On ARM64, the freestanding UVM bridge emits the existing Linux pre- and
post-MMIO trace events around each ordered access. An ARM64 QEMU guest
with MMIO tracing enabled checked all four events, their register addresses,
32-bit widths, and values through the C and Rust polling paths.

With Linux allocation profiling enabled, the freestanding UVM bridge
registers allocation tags and restores the calling task's tag around
virtual and exact-page allocations. Linux 6.12 and 7.3 RT debug guests
measured 8,192 tracked bytes in each allocation class for both the C and
Rust bridges before freeing the allocations and unloading the modules.
A 7.3 guest with a deliberately changed tag reported the Linux warning
and completed the same allocation and unload checks. An ARM64 profiling
debug guest passed the deferred polling and MMIO trace checks with both
bridges.

With typed slab caches enabled, the Rust bridge uses the kernel
compiler's allocation token for its physical-address array and the
untyped token for zeroed byte buffers. Acer guests with kernel Rust
support enabled and disabled verified that both bridges allocated the
address array from the same typed cache and passed the allocation
resource and unload checks.

The freestanding UVM bridge also builds with normalized KCFI, FineIBT,
and static ARM64 shadow call stacks. The instrumented guests matched
all 82 exports and passed the deferred polling callback and module
unload checks. With FineIBT and BHI protection enabled, Clang and Rust
emitted the same type hashes and argument arities for all 82 UVM exports
and the seven modeset callbacks. The Acer guest verified the kernel's
FineIBT+BHI mode and exercised indirect calls through both bridges. The
Clang 22 build was also verified with bindgen 0.72.1 and libclang 22.

Unnormalized KCFI uses C scalar encodings at the UVM entry points and
when the deferred worker calls a stock event handler. Plain KCFI and
FineIBT+BHI guests both matched the hashes for all 82 UVM exports and
passed indirect-call, polling, and unload checks.

With dynamic ARM64 shadow call stacks, the freestanding bridges
reserve x18 and emit PAC instructions with asynchronous unwind records
for the Linux module loader. Acer guests checked the loaded entry
instructions in the C and Rust modules. The kernel patched the
instructions into shadow-stack pushes with PAC disabled and retained
PAC instructions with PAC enabled. Modeset callbacks, UVM polling,
and module unload passed in both modes.

Guests with KCFI and either static or dynamic shadow call stacks
matched Clang's type hashes for the 82 UVM exports, the modeset
export, and all seven modeset callbacks. Both configurations passed
the indirect-call and unload checks.

On Clang ThinLTO, distributed ThinLTO, and full-LTO kernels, Rust
optimizes each bridge crate in the corresponding mode and supplies
native code to Kbuild. Acer guests verified the 82 UVM type IDs,
seven modeset callbacks, and clean module unloads under FineIBT+BHI
for each LTO mode.

Clang RANDSTRUCT builds pass Kbuild's layout flags to bindgen so
Rust sees the same offsets as the kernel. On KCFI kernels with module
versions, the bridge build makes Kbuild's discardable addressability
records visible to modpost. The module linker removes those records.
An Acer guest with full randomization, genksyms and FineIBT+BHI loaded
both Rust bridges, verified live UVM DMA masks and callback calls, and
unloaded the modules cleanly.
A separate PREEMPT_RT guest with allocation profiling verified
8,192 live tagged bytes for virtual memory and 8,192 for exact pages,
matching the C bridge.

With GCC RANDSTRUCT, Kbuild asks the active compiler and plugin for
the offsets needed by the Rust UVM bridge. The build extracts Rust
constants from compiler output and links the Rust bridge object. Acer
guests exercised both UVM callback table variants, live DMA masks,
VMA write sequencing, allocation profiling, and modeset callbacks.

The freestanding UVM bridge follows the kernel's mmap write-lock
assertion before reading the VMA sequence. It checks lock ownership
through lockdep or reads the rwsem's writer state, using the layout for
PREEMPT_RT when enabled. A Linux 6.12 debug guest checked that the Rust
bridge accepts a held write lock and emits the same recoverable
warning as C when the test caller holds only the read lock.

For the older mmap assertion used by Linux 6.6, the freestanding
UVM bridge checks lockdep write ownership and preserves DEBUG_VM's
separate rwsem check. Acer guests compared C and Rust with a write
lock, a read lock, and no lock in configurations with and without
lockdep. An unlocked rwsem produced the kernel's `dump_mm` output and
a fatal BUG in both implementations.
With `CONFIG_BUG=n`, lockdep still evaluates write ownership and the
architecture still traps on an unlocked rwsem after `dump_mm`. Rust
preserves those checks and emits the raw trap used by the kernel. Linux
6.6 x86-64 and ARM64 guests matched the C bridge's read-lock and unlocked
behavior and all 82 export CRCs with `CONFIG_BUG=n`. The x86-64
`CONFIG_BUG=y` regression also matched C.

The freestanding bridges support classic export records that store
absolute pointers on 64-bit kernels. Acer's Linux 5.15 test kernels
used this layout on x86-64 and ARM64. The Rust modules matched the C
modules' 82 export CRCs on each architecture. Versioned consumers
exercised modeset callbacks and UVM deferred polling, and both bridges
unloaded. The ARM64 enforcing CFI guest rejected both deliberate
signature mismatches.

Linux 4.9 also uses two absolute pointers per export, with a pointer-sized
CRC record. The freestanding Rust modeset bridge matches the C export CRC
and the eight-byte relocation on x86-64 and ARM64. Acer's Linux 4.9.337
guests used a versioned consumer to exercise all seven callbacks and
unloaded both bridge implementations. With export trimming enabled, the
Rust object retains the Linux 4.9 fixdep dependency stamp and emits the
export only when selected. Linux 4.9 predates the UVM bridge's kvmalloc API.

Linux 4.14 uses two absolute pointers per export and 32-bit CRCs. Its
UVM bridge initializes the older delayed-work timer, including the
work pointer carried in the timer's data field, and uses the matching
workqueue lockdep API. On x86-64, objtool receives a separate section-name
table and generates the kernel's ORC unwind metadata for both Rust objects.
Versioned consumers on Acer's ARM64 and x86-64 Linux 4.14.336 guests
exercised the modeset callbacks, UVM DMA masks, vmalloc page translation,
deferred polling, and clean unload with both bridge implementations.
A second ARM64 guest repeated the checks with lockdep and workqueue
debug objects enabled. The Rust and C bridges matched all 82 export CRCs. The
x86-64 guest had no active SME.

Before Linux symbol namespaces, classic records contained only a value
and a name. Both Rust bridges preserve that layout on ARM64
Linux 4.19.325-cip128. The UVM bridge also implements the older inline
VMALLOC range check and DMA-mask updates on this ARM64 kernel. The
C and Rust builds matched all 82 export CRCs. The Acer guest exercised
modeset callbacks, accepted and rejected DMA masks, translated a
16 MiB vmalloc-backed allocation, polled UVM, and unloaded both bridges.
A separate build verified that old fixdep tracks the selected exports
and that the final modules follow an empty export selection.

On x86-64 Linux 4.19.325-cip128, the Rust UVM bridge uses the device's
DMA ops or the x86 defaults, preserves the SME warning check, and reads
the running kernel's vmalloc base and paging depth. The modeset and UVM
Rust objects pass the kernel's objtool stage and match all 82 stock
export CRCs. Acer booted the kernel with four-level paging under KVM
and five-level paging under QEMU TCG. Both guests compared the C and
Rust DMA-mask outcomes, checked every page in a 16 MiB vmalloc-backed
allocation, exercised the modeset callbacks and UVM polling, and
unloaded both bridges. The guests had no active SME.

Classic PREL32 kernels can trim the Rust bridges' unused exports.
Both bridges follow Kbuild's autoksyms selection and emit the dependency
markers that trigger a rebuild when it changes. For older kernels such as
Linux 5.15, Rust also supplies the ELF CRC table the module loader reads.
Linux 5.15 and 6.1 guests matched all 81 selected export CRCs against C,
checked a trimmed UVM symbol, and loaded and unloaded both bridges
with every export trimmed. Restoring the selection restored the CRCs.

Some downstream kernels combine modern `.export_symbol` records with a
dependency parser that predates Rust. The bridge recipe removes rustc's
environment comments and retains the generated-file dependencies. Both
Rust bridges loaded and unloaded on Acer's CentOS Stream 9
`5.14.0-769.el9.x86_64` guest. They exercised all seven modeset callbacks
and deferred UVM polling. Their one modeset and 81 UVM export CRCs
matched the C bridges built against the same kernel package.

Rocky Linux 8.10's packaged objtool crashes on the Rust objects before
the classic CRC link. The freestanding build resolves those CRCs before
running objtool and records the invocation in Kbuild's incremental
command.
Acer booted Rocky's x86-64 stock 4.18.0-553.193.1 and RT
4.18.0-553.190.1.rt7.531 packages with both Rust bridges and their ORC
metadata. Both guests matched all 82 stock export CRCs against C,
exercised modeset callbacks, validated vmalloc page translation, ran
deferred UVM polling, and unloaded the modules.

## Retained C sources

The six driver modules build exclusively from Rust on Acer. The UVM
compatibility module owns resource setup, VMA write locking, deferred
polling, and module teardown in Rust. The original modeset and UVM C
bridge implementations are available at `f8c5c44a` for comparisons.

Acer's UVM build audit selected the existing Rust object on 19 kernel
configurations, including native Rust, Rocky RT, ARM64 legacy CFI,
KCFI, and per-VMA lock variants. Linux 4.9 supports the Rust modeset
bridge and lacks the UVM allocator API. The Rust UVM build reports an
unsupported configuration when a required kernel ABI is unavailable.
The Linux 6.6 guest matched the C reference export CRCs and verified
the UVM parameter, per-VMA write lock, deferred polling, and unload.

The RTX 2060 passthrough guest loaded both compatibility bridges at once,
resolved both stock export sets, and unloaded them before exercising the
native UVM device and the compiled CUDA kernel. It verified all 64 CUDA
output words, queried NVML temperature and fan speed, passed DRM atomic
TEST_ONLY, and unloaded the driver cleanly.

On genksyms kernels, Kbuild feeds the stock ABI declarations and the
Rust objects' export lists directly to the versioning tool. Acer's Linux
5.15 RT and 7.3 guests loaded both bridges with consumers built against
the earlier CRCs. A nested ABI header change also triggered an
incremental rebuild. On gendwarfksyms kernels, the generated
`nv_bridge_abi_types.c` supplies name-bearing DWARF parameter types.
GCC emits those types from external inline definitions without machine
code. Clang uses ordinary definitions to retain parameter names.
Neither metadata object is linked into the bridge. Acer's GCC 14
versioned guest loaded both bridges with all 83 original CRCs.
Clang 22 also reproduced its earlier CRCs for all 83 exports.

The MMU oracle in `tools/mmu_oracle_encoder.rs` is a standalone Rust
translation of the pinned NVIDIA reference functions. It shares no
driver encoder code. The offline gate checks that it reproduces all
1,366 PTE vectors and 16 Volta PDE vectors from the original C.
`python3 tools/check_mmu_oracle.py --reference-c` also recompiles the
original functions under `abi/mmu/` and checks the same vectors. The
tool verifies the original source hashes in both modes. The files
under `analysis/` preserve Linux source excerpts. The C snapshots
under `reports/checkpoints/` record pre-migration implementations
and test fixtures.

The offline gate also runs standalone Rust timing models against 400
host delay and scheduling vectors, 2,304 GPU timeout vectors, and 512
thread timeout vectors recorded from NVIDIA 580.178.04. The system-time
fixture checks the native Rust adapter against the reference conversion
in 35 cases, including wrapped seconds and fractional-microsecond
truncation. The timing scripts accept `--reference-c` to recheck against
the original NVIDIA sources. Running the timing tools without a source
or reference option verifies the pinned vectors in Rust. Regeneration
uses an explicit reference source or reference mode, so the pinned
vectors retain independent C provenance. Acer verified the Rust checks
in a Linux 7.3.4 KVM guest.

The UVM and display ABI probes generate Rust bindings from the NVIDIA
580.178.04 headers and measure layouts with Rust's size and offset
primitives. Both NVIDIA source trees agreed on 45 UVM ioctl routes and
122 parameter fields. Acer compared the complete UVM and display probe
output to the original C measurements inside its Linux 7.3.4 KVM guest.

The detailed DRM/NVKMS verifier measures all 24 DRM ioctl numbers and
90 DRM fields, the NVKMS ioctl and its three fields, and 23 GPU capability
fields. The full JSON report matched the original C-based verifier, and
its Rust probes reproduced those measurements inside the Acer guest.

The GSP 620 verifier measures 106 firmware constants, offsets, and
MCTP/NVDM framing values from NVIDIA's headers. Its Rust results matched
the original C probes on 620.70.06 and 620.73.04, with the 620.73.04
probe also verified inside the Acer guest.

The GV100 comparator builds its 14 header-based probes in Rust. The
layout, firmware mapping, MMU, fault and access-counter, and command
encoding probes reproduced their original C outputs byte for byte in
the Acer guest. The comparator also reuses the Rust probe for the 45
public UVM routes.

The system-memory ABI verifier checks the 128-byte NVIDIA allocation
structure and its field offsets on x86-64 and i386. The maintainer GPFIFO
check runs a Rust translation of the pinned NVIDIA setter against the
independently measured Volta class fields. It reproduced the 50 pinned
vectors in the Acer guest and supports an explicit `--reference-c` check
against the original implementation.

The standalone TLB, shared-root copy and fill, and RAMIN page-directory
tools also run in Rust by default. Acer compared all 1,362 vectors with
the original NVIDIA routines in its KVM guest. Each tool can recompile
the pinned routines for an independent comparison with `--reference-c`.

The VGX configuration test compares NVIDIA's conftest output with the
Rust timer provider and Make configuration across 512 environment cases
and 343 command-line cases. The normal check builds nine Rust profiles.
The explicit `--reference-c` mode also compiles all eight original C profiles.

## RTX 2060 passthrough baseline

Acer passed an RTX 2060 (TU106, 10de:1f08) through to a QEMU/KVM guest running
`7.3.4+deb13-amd64-rust100`. The guest loaded and unloaded the main module
from commit `2778806d` (SHA-256
`208dd621864859015d3d29b352ea879fdf07f678c4638945ecbcdf5245a1acad`).
With `gsp_abi=580 driver_version=580.178.04 strict_version_check=1` and the
RMAPI namespace launcher, the compiled SM75 CUDA smoke test returned Driver
API version 13000, matched all 64 output words, and destroyed its context.
The same CUDA binary returned status 803 under the default module parameters,
both directly and through the launcher. This run covers compute and teardown.
The event workqueue port repeated the same CUDA and teardown pass with module
SHA-256 `13d95996e2d03a58f06e5e5308eccde33c424173f8d916f962d60b8a97654d13`
in Acer's `vfio-2060` tmux window. The UVM memory port repeated that pass with
module SHA-256 `b7b37d85a8010f771fc70846642a2764b1a71b95546ce82d3fe0982eb189a14d`
in the `vfio-uvm` window. In `vfio-uvm-device`, module SHA-256
`e6c23fddfbe3a6d6cbc7cea92cce6543697239586cddfa9c43671b29d88272cc`
passed the UVM file smoke test and the same CUDA and teardown checks.
The UVM worker port passed the same checks in `vfio-uvm-workers` with module
SHA-256 `9a3ab3eae7aaffcdf7442004ab7adfb692138808b232a2cdb40e1d7de3b2b324`.
The managed-memory workload verified 64 pages with zero mismatches and a block
sum of 2080. The guest log did not record any replayable-fault batches, so this
run does not establish that the fault polling path serviced a hardware fault.
The UVM DMA port repeated the UVM file, CUDA, and 64-page managed-memory
checks in `vfio-uvm-dma` with module SHA-256
`d114ea07837d7392fcedbfc2779ccafa00d0bb057c0c11c1e73d975438207847`.
The nano timer port repeated those checks in `vfio-nano` with module SHA-256
`b35f49ae4efe6ed83c06e34c79fc4ab0555e248abe5e137f9043569e86594c85`.
The registry port repeated those checks in `vfio-registry` with module SHA-256
`74b247f3511500aba2d7fdc5dbb5d5b4336621c4b2504217eb99830a4c1688bd`.
The IRQ port repeated those checks in `vfio-irq` with module SHA-256
`0ea28c402755ba681f1150ec23ace8007f632cd8918578afa38f2eb515a3de44`.
The coherent DMA port repeated those checks in `vfio-dma` with module SHA-256
`a97b1c8b157fa1704f854c291693767738c4973e65081a61dece30b896cfaf9c`.
The GSP services port booted GSP-RM and repeated those checks in `vfio-gsp`
with module SHA-256
`138bf04be81d58edd9f07eedd427a34dabd93e5d7ec17b2060e82874aa5ae594`.
The guest reported a primary display, but the firmware returned no valid
`_DOD`, JT, or Optimus method data on this hardware configuration.
The ROM firmware port repeated the UVM file, CUDA and 64-page managed-memory
checks in `vfio-rom` with module SHA-256
`bfdfd873c07aa537441df8ef7a9f10cc148a487b08f76d497949ea7613d7d996`.
Both EDU guests passed 947 ROM assertions, including 12,305 DMA readback bytes
and one injected write-back restoration retry. The RTX 2060 run used
`--rombar-off` and covered compute and teardown.
The scheduling port repeated the UVM file, CUDA and 64-page managed-memory
checks in `vfio-scheduling` with module SHA-256
`2bdfcca1bc6c32190098ee2c060f46df1684dd47343be2b1bda1888e2ecbed6c`.
The UVM page port repeated the UVM file, CUDA and 64-page managed-memory checks
in `vfio-uvm-page` with module SHA-256
`32463b6d4b58339287fdabedc2d050a5c860d3ca5baa540cddd2f9d8f9e35ad4`.
The diagnostic port passed 120 native control checks in an empty-target guest
with `run_selftest=0` and 116 with strict version checking in Acer's
`vfio-diagnostic` window. Both guests passed five i386 control checks. The
RTX 2060 guest also passed the UVM file, CUDA and 64-page managed-memory checks
and unloaded module SHA-256
`cd91dd3bccc0a261e0b75d8ed4db80993f447e604d39776a30266fbbcf77905b`.
The hwmon port repeated the UVM file, CUDA and 64-page managed-memory checks
in `vfio-hwmon` with module SHA-256
`47566d8b67887918ce3716d1c0b8322e2bc52a53d82cc81fc9f4593728926c56`.
The RTX 2060 reported 55.781 °C before a six-iteration CUDA smoke
loop and 55.625–55.875 °C across four
hwmon samples around that loop. NVML subsequently returned 55 °C and 42%
fan speed. Display, fan RPM and sustained load still require separate tests.
The native PCI driver passed load and unload in a GPU-free guest with
`pci_target=`, the default wildcard, and a comma-separated BDF list. In
`vfio-pci-driver`, the second entry in `0000:fe:00.0,0000:01:00.0` matched the
RTX 2060. UVM, the compiled CUDA kernel, and 64-page managed-memory checks
passed before clean unload of module SHA-256
`7f97e70b075b5f03a17141fa11f842e4cb982a24ef3475bf90e3ff53d67e2efe`.
Physical PM and PCIe AER callback execution remain unverified.
The x86-64 PCI adapter build passed a bidirectional BAR1 readback, UVM,
the compiled CUDA kernel, and the 64-page managed-memory test in
`vfio-pci-adapter`. The driver unloaded cleanly with module SHA-256
`6a718e1b43466a0d49caa0dae623f82250d8d0fe38d78767d6911c600243c95c`.
The EDU guests passed 220 assertions per IRQ mode with and without IOMMU.
Live ReBAR resizing requires separate verification.

The EDU module entry point and PCI registration are in
`tests/vm/edu_module_native.rs`. The RMAPI guest client in
`tests/vm/rmapi_user_test.rs` preserves the 457 assertions from the original
C client. The kernel-side Rust checks cover UVM DMA reference counts, RMAPI
system-memory DMA and pin lifetime, and the telemetry and register fixtures.
Acer's EDU guests passed with MSI and INTx, with and without a translating
IOMMU.

## Migration order

1. Build and boot the matching Rust 1.100 kernel. Retain the old kernel as a
   boot option. Do not load an experimental native driver on the live GPU until
   the offline gate passes.
2. Establish a native Rust module entry point and connect it to the existing
   Rust core using C ABI functions, all compiled with Rust 1.100.0. The ABI is
   between Rust crates, not a C implementation layer.
3. Move PCI and device-node registration, file lifecycle, RMAPI and UVM user
   copies, DMA and IRQ helpers, telemetry, and work scheduling into Rust.
   Preserve callback ordering and ownership rules from the current adapters.
4. Port the modeset, DRM, and peermem companion modules. Preserve exported
   symbols required by the optional stock-module bridges and RDMA callers.
5. Remove every C object from the four driver-module Kbuild targets and stop
   compiling driver C sources. C files used only as test fixtures are separate.

## Acceptance gates

- Kernel `CONFIG_RUST=y` and `CONFIG_RUSTC_VERSION_TEXT` report Rust 1.100.0.
- The four standalone modules and both stock-module bridges build against
  that kernel with no C driver objects.
- `tools/validate_all.sh --offline` and the kernel-module hygiene gate pass.
- On Acer, repeat bounded first-open, NVML, CUDA Driver API, compiled kernel,
  sustained load, and thermal/fan checks through the namespace launcher.
- Verify the loaded module and userspace remain functional after each native
  Rust boundary replacement. Do not infer display support from compute success.

GPU ownership now uses native Rust for the PCI reference, registry publication,
first-open misc node, operation lease, and delayed cleanup. The runtime worker
keeps the existing power-reference and RMAPI lock order, parks between GPU
requests, and joins before PCI removal can release memory mappings. Module
parameters keep their existing names, defaults, and sysfs permissions. The
EDU guest uses the same Rust owner, with automatic engine startup disabled.

On Acer, the full offline gate passed with 1,425 Rust tests and both EDU IRQ
modes with and without IOMMU. The RTX 2060 VFIO guest opened the per-GPU misc
node and verified the read-only runtime parameter and a writable parameter.
UVM loaded, the compiled SM 7.5 CUDA kernel verified 64 output words, and the
managed-memory workload verified 64 pages without mismatches. Hwmon reported
56.0–56.3 °C during repeated compute launches, and the module unloaded cleanly.
The tested production module SHA-256 was
`535ab29e6d90c33d3d9e25795f1dcaf45470c6811f4286632aff06d1de705c1b`.

The RMAPI capability character device and procfs `params`, `registry`, and
capability files now use Rust. The RTX 2060 VFIO guest opened the dynamic
`nvidia-caps` major, checked the MIG minor table and file modes, verified
the procfs metadata, ran CUDA and managed memory, and unloaded cleanly.
The full offline gate and the virtual DRM/NVKMS smoke test passed. The
tested production module SHA-256 was
`09546c8c6859bca72921ad9cf627463643ad8b8fb91ad581e626fe60a7942800`.

The standalone modeset module now uses kernel Rust for both NVKMS device
nodes, native and compat ioctls, per-open device and swap group ownership,
DMA-BUF surface backing and cross-file surface grants. The Display RM
allocation, control, duplicate, and free command packets are also assembled
in Rust. The virtual desktop guest passed the full DRM/NVKMS smoke test,
including a surface grant, import, release, and clean unload. The RTX 2060
VFIO guest opened both NVKMS device names, allocated and freed an NVKMS
device, rejected a short request, and completed CUDA and managed memory.
The tested modeset module SHA-256 was
`d509bd441732adb1712ec3069c19a8631f7663ee788d83d3204478588984cf5d`.

Modeset semaphore values, RM references, and explicit-sync waiters now
use Rust. The virtual desktop guest verified the already-signaled path,
a pending fence that wakes after a semaphore update, and waiter cancellation
on timeout with `ETIMEDOUT`. The offline gate passed. The RTX 2060 VFIO
guest verified both NVKMS nodes, CUDA, managed memory, and clean unload.
The tested modeset module SHA-256 was
`a1743302f579bb0302b6928bb9745e30fc51140f173f458f98099d7bd2b4aa7a`.

The standalone modeset module initializes, registers its parameters and
lifecycle callbacks, and tears down its workqueue in Rust. Connector discovery
and EDID retrieval keep the NV0073 control payloads and the same virtual EDID.
The firmware EDID size must fit both the caller's output buffer and the NV0073
payload. The virtual desktop guest verified the EDID property and block
checksums. The RTX 2060 VFIO guest checked the modeset parameter values and
permissions, updated the allocation limit, and passed the NVKMS node, CUDA,
managed-memory, and clean-unload checks. The full offline gate passed.
The tested modeset module SHA-256 was
`8901cc67629189a2b9bfde94162ca31e57a609f4036d7d45d0166a559fab2050`.

The modeset vblank worker, per-head state, event counters, and IRQ registration
now use Rust. Removing the modeset lifecycle callbacks waits for in-flight
invocations before teardown. The virtual desktop guest set a mode, waited for
the vblank sequence to advance by at least two frames, disabled the CRTC,
and unloaded cleanly. The full offline gate and RTX 2060 VFIO NVKMS, CUDA,
managed-memory and unload checks passed. The tested modeset module SHA-256 was
`dc7936cc54912d1b3abd9ca10c4dc26be7f6149c67296edc64079d90e3a636b2`.

Display RM sessions, BAR mappings, coherent pushbuffers, and NvDisplay
head programming now use Rust. The virtual desktop guest passed the
modeset and vblank checks. With the virtual connector disabled, the RTX 2060
VFIO guest registered the real DRM device and reported four CRTCs, eight
connectors, and 24 modes on one connected display. The same run passed
CUDA and managed memory and unloaded the DRM, modeset, and main modules.
The tested modeset module SHA-256 was
`7a6f0e37a53503184bf80a266b583ac9f7b58f04e5a56f87d6ce86a7d6c350ce`.

The modeset backend now owns its devices, framebuffer pages, VRAM
and RM handles, import and export tokens, and KAPI table in Rust. Its
Kbuild manifest contains seven Rust objects and preserves the
`nv_rs_kms_get_ops` export. The full offline gate passed with 1,425
tests. The virtual desktop guest passed GEM, PRIME, NVKMS surface sharing,
fences, vblank, and unload. The RTX 2060 VFIO guest registered the physical
DRM device, enumerated 24 modes on a connected display, allocated and freed
an NVKMS GEM object, ran CUDA and managed memory, and unloaded cleanly.
The tested modeset module SHA-256 was
`d845ba917449696fc80d1c3d26db6861c24440f6bcb50e794188d9488355fe16`.

The DRM module now registers its parameters, discovers the GPU, and retires
KMS callbacks and fence work in Rust. The virtual desktop guest passed GEM,
PRIME, vblank, and clean unload. With virtual display disabled, the RTX 2060
VFIO guest checked all three read-only DRM module parameters, registered the
real DRM device, allocated and freed an NVKMS GEM object, ran the CUDA and
64-page managed-memory workloads, and unloaded cleanly. The offline gate
passed with 1,425 tests. The tested DRM module SHA-256 was
`bcf5d82ca10fddd8640c173c7572657a1ef73dd7b30bc6cc1aaa5c434d9270f5`.

The DRM GEM object and VMA callbacks now implement allocation, release,
PRIME scatter/gather import and export, page faults, and CPU mappings in
Rust. Shared NVKMS mappings are published atomically and released with
the last backing reference. The virtual guest passed the desktop smoke
test, mapped an imported udmabuf, and reused one NVKMS mapping across two
PRIME fence contexts. The RTX 2060 VFIO guest wrote and read back BAR1
and system-memory GEM allocations, ran CUDA and managed memory, and
unloaded cleanly. The offline gate passed with 1,425 tests. The tested
DRM module SHA-256 was
`c1271954b8a7b72cbc59dc574198d63c567a8c4330b2776d39ff2670cef44fce`.

The GEM ioctls, dumb buffers, and framebuffer callbacks now use Rust.
Framebuffer initialization retains the per-plane size and contiguous
DMA-BUF checks. The build generates the framebuffer layouts from the active
kernel headers with bindgen. The virtual guest verified framebuffer setup,
PRIME, userspace memory, and rollback of a partial userspace pin without
leaking locked-memory accounting. The RTX 2060 VFIO guest rechecked BAR1
and system-memory GEM mappings, CUDA, managed memory, and clean unload.
The offline gate passed with 1,425 tests. The tested DRM module SHA-256 was
`321e9db0c5cf04b578a3c5c0b6dfb30a7502bab9ca3b507986c2414ee41b0c82`.

DRM plane checks and CRTC callbacks now use Rust, including head commits,
primary and cursor backing, and event delivery under DRM's vblank lock.
The generated layouts matched the active kernel C sizes and field offsets.
The virtual guest performed a modeset, observed advancing vblank and
unloaded cleanly. The RTX 2060 VFIO guest validated a 1920x1080 atomic
state with DRM TEST_ONLY, verified CUDA, managed memory and both BAR1
and system-memory GEM mappings, and unloaded cleanly. The offline gate
passed with 1,425 tests. The tested DRM module SHA-256 was
`6d8a557d1ec5317578ad4728eefcc797973dfc277255415ecd0e9914eab5351d`.

DRM now sets up its planes, CRTCs, encoders, and connectors in Rust. EDID
probes and per-file capabilities and identifiers also use Rust. The virtual
guest checked the EDID and its checksums, performed a modeset, observed
vblank, and unloaded cleanly. The RTX 2060 VFIO guest found four CRTCs and
eight connectors, with 24 modes on the connected display, and validated
1920x1080 with DRM TEST_ONLY. The offline gate passed with 1,425 tests.
The tested DRM module SHA-256 was
`a713b6d375226efbd49c845fc9824b16001a37c8918d8de2c6e54b43f41b05f3`.

The DRM driver and file-operation tables, GPU registration, and KMS
hotplug, suspend, resume and vblank callbacks are Rust. Linux DRM owns
the order of teardown so embedded KMS objects are released before the
driver's device storage. The virtual desktop and the physical RTX 2060
VFIO guest both unloaded cleanly. The physical guest verified the
alternate driver name, the DRM module parameters, both GEM backing types
and a 1920x1080 atomic TEST_ONLY state. The full offline gate passed with
1,425 tests. The tested DRM module SHA-256 was
`ab7dde98dc26f42bd26a17f19477fc9ab95315abd9a5a5eb49c193c06a380ec1`.

The NVIDIA DRM ioctl descriptor table and the CRC, connector mapping,
and permissions handlers are now Rust. The Rust and C descriptor objects
matched across all 25 slots, including the reserved slot, command values
and permission flags. The virtual desktop verified the connector and CRC
ioctls, and both virtual and RTX 2060 VFIO guests passed clean unload.
The offline gate passed with 1,425 tests.

The standalone DRM module now builds entirely from kernel Rust. The
SEMSURF and PRIME fence contexts, synchronization ioctls, queue callbacks,
and reservation updates moved to Rust. The native ioctl table matches
all 24 encoded commands in the independently compiled reference fixture.
The virtual guest verified a pending PRIME fence that signaled after its
semaphore was updated, SEMSURF synchronization, vblank, and unload. The
RTX 2060 VFIO guest passed 1920x1080 atomic TEST_ONLY, BAR1 and system
memory GEM mappings, CUDA, 64-page managed memory, and clean unload.
The full offline gate passed with 1,425 tests. The tested DRM module
SHA-256 was
`9275fc057ecaa30af3d8639b491aaf84751f1d78dd808a574fa5758c9fa8ae3a`.

The main module now samples Linux thread-group identity, credentials,
priority, and command names in Rust. The existing RCU lifetime and
initial PID and user namespace semantics are retained. Both the
virtual and RTX 2060 VFIO guests set, read, and cleared a GPU priority
override for a live process through procfs. The offline suite passed
1,425 tests, and the physical guest passed CUDA, managed memory, and
clean unload. The tested main module SHA-256 was
`9fa9879d2fe56118342deb97dd2f48b151b79b1e4176242abab688a77eb8ae03`.

RMAPI module parameter storage and registration now use Rust. The
parameter names and descriptions matched the previous `modinfo -p`
output exactly. The virtual guest checked sysfs permissions, confirmed
that the NVreg system-memory-pool alias shares its storage, and rejected
an out-of-range priority toggle. The RTX 2060 VFIO guest confirmed the
requested firmware ABI and driver version, ran CUDA and managed memory,
and unloaded cleanly. The offline gate passed with 1,425 tests. The
tested main module SHA-256 was
`bcb31e6c03b9dfbcddb01190ee240ef51348aec263db94bb9e55bd1ba2e360bf`.

The RMAPI x86 CPU topology probe now uses Rust. The virtual guest verified
the two-vCPU topology, and the RTX 2060 VFIO guest verified the four-vCPU
topology, CPU identity, and cache-line size through the RMAPI ioctl. The
physical guest also passed CUDA, 64-page managed memory, and clean unload.
The offline gate passed 1,425 tests. The tested main module SHA-256 was
`6968c543343b684011eaaed57e528917b21c3b11e4ab86ba3f6e4e663fda2f16`.

The RMAPI ioctl transport now uses Rust for native and compat command
decoding, GPU descriptor admission, and nested userspace copies. The
virtual and RTX 2060 VFIO guests verified allocation and release
through the transfer envelope, invalid command and buffer handling,
and empty event reads. The physical guest passed CUDA, 64-page managed
memory, DRM atomic TEST_ONLY, and clean unload. The offline gate passed
1,425 tests. The tested main module SHA-256 was
`c865b676b5ef6a9472d6f663588793dae13742dfa5412ce3d886e76d7b999506`.

The remaining direct RMAPI ioctls and the dataless file-event poll and
wakeup callbacks now use Rust. Guest checks exercised control-fd
association, empty events and polling, the NUMA and raw BAR1 export
capability checks, and a zero-byte export. The RTX 2060 VFIO guest
also verified the device interrupt ioctl, rejected an invalid
device NUMA state, passed CUDA and 64-page managed memory, and
unloaded cleanly. The offline gate passed 1,425 tests. The tested main
module SHA-256 was
`038f81412d52cf721dc272d254b59d0a5a3f33628dccd40707a9a2284f346d66`.

Deferred RMAPI GPU event delivery and the GPU priority worker now use
Rust. The priority worker keeps the 250 ms refresh, and teardown
prevents further scheduling before joining it. The virtual and RTX 2060
VFIO guests verified a live process's priority override after one
second, then cleared it and unloaded. The physical guest also passed
CUDA and 64-page managed memory. The offline gate passed 1,425 tests.
The tested main module SHA-256 was
`f83736677cbcaf25de4816e0c8fe34b2f3f9dd8730ad2749b34fbcb42c7c3db5`.

RMAPI character-device operations, file lifetime, GPU device lookups,
DMA lease acquisition, and telemetry updates now use Rust. GPU attach
rechecks the slot generation after runtime startup. Virtual and RTX 2060
VFIO guests verified 128 control-device open and close cycles and
nonseekable file descriptors. The physical guest also verified the GPU
device ioctl, CUDA, 64-page managed memory, and clean unload. The
offline gate passed 1,425 tests. The tested main module SHA-256 was
`39d00ed2820d937e4e26584bf208178fef442c7bf5d0b4ccd8cf540602ee5e77`.

RMAPI BAR0 and BAR1 mapping setup now uses Rust for both user and
kernel callers, including scatter-gather address validation and
ownership transfer. The virtual guest passed desktop and file lifecycle
checks. The RTX 2060 VFIO guest passed CUDA, 64-page managed memory,
DRM BAR1 and system-memory mapping, and clean unload. The offline gate
passed 1,425 tests. The tested main module SHA-256 was
`eea382f4f202b8febed09cd0152fd68454821b1c1ccf6307756b0b61b0750bfa`.

RMAPI's x86-64 system-memory views, mapping context setup, and mmap
and fault callbacks now use Rust with sparse VMEMMAP. The EDU guest
passed the system-memory and pinned-page cache checks with and without
IOMMU. The RTX 2060 VFIO guest passed CUDA, 64-page managed memory,
DRM buffer mappings, and clean unload. The offline gate passed 1,425
tests. The tested main module SHA-256 was
`abc829ab6e151f37b383d8e44a07d822544e8c7f15d71588fceb64e808e4a21b`.

Pascal USERD aperture admission and revocation now use Rust. The
emulated-device probe checked owner sharing, reservation during a zap,
and the lost-power latch across suspend and resume transitions with and
without IOMMU. The RTX 2060 VFIO guest passed CUDA, 64-page managed
memory and clean unload. The offline gate passed 1,425 tests. The
tested main module SHA-256 was
`4728111f7ce60bd8e25c661287df52dce4e9adaa62e06230946cb90331c54c56`.

RMAPI system-page allocation, pool ownership, and per-device DMA
mapping caches now use Rust on the x86-64 sparse VMEMMAP build.
Emulated guests verified that a reused page is zeroed, a three-page
contiguous allocation remains physically contiguous, and batch and
single DMA lookups agree with and without IOMMU. The RTX 2060 VFIO
guest passed CUDA, 64-page managed memory, and clean unload. The
offline gate passed 1,425 tests. The tested main module SHA-256 was
`076f711f5b1252924a81720cb75bce51e66f998dcf8d9131521b36a7a5a597b0`.

Long-term RMAPI user pins and system-memory allocation teardown now
use Rust on the x86-64 sparse VMEMMAP build. Emulated guests checked
pinning through cached, uncached and write-combined areas, alias
rejection, and retention of backing allocations until the last pin
was released, with and without IOMMU. The RTX 2060 VFIO guest passed
CUDA, 64-page managed memory, and clean unload. The offline gate passed
1,425 tests. The tested main module SHA-256 was
`62aace47e43eb785498ea3c6104ae7a08197887a7f02c65c0a8b0a52b5a6e060`.

RMAPI PCI-node registration, removal, runtime attachment, fault
reporting and read-only per-GPU procfs callbacks now use Rust.
A minor stays reserved until the previous miscdevice and callbacks
have been retired. The emulated guests passed remove and re-add,
the major-195 aliases, and procfs information, power and registry
checks with and without IOMMU. The RTX 2060 VFIO guest passed
the procfs checks, CUDA, 64-page managed memory and clean unload.
The offline gate passed 1,425 tests. The tested main module SHA-256
was
`b15631a689226849452029dbc1031ac3e8e5959fb8fbeda3992101346fae0d4d`.

RMAPI initialization, state ownership, major-195 alias registration,
shutdown, and procfs directory and version registration now use Rust
on the Acer kernel. The emulated guests checked the compatibility
devices, compiler and driver version reporting, and clean shutdown.
The RTX 2060 VFIO guest verified the native version entry, ran CUDA and
managed memory, and unloaded successfully. The offline gate passed
1,425 tests. The tested main module SHA-256 was
`7b72178ded36dbb3590f0363250b31c0bfe8e9e0a1f77407c5f7708b8cb5a903`.
