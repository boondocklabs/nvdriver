# GP104 clock bring-up checkpoint

The ASUS GTX 1070 (`10de:1b81`, subsystem `1043:8598`, VBIOS
`86.04.26.00.61`) was captured through the raw PROM window on loom.local.
The 256 KiB capture has SHA-256
`7a8705cf1a69058c028361aadc05ec0ae0ee2a66f121d79d0a7e6d27525bc33c`.
It is an offline test input and is not committed.

The first PCI image is 60 KiB and the UEFI image is 68 KiB. BIT pointers past
the legacy image address the board-data tail after UEFI. `rom_image` compacts
this into the logical image consumed by the existing parsers. The GP104 base
clock header is 16 bytes, versus GP107's 18. Its FLL records use `0xff` in
byte 8. Four GPC FLLs are described in the ROM; three are active on this card.

Offline comparison against the stock 580.178.04 mmiotrace at each board-object
group upload found exact byte matches for VFE variables/equations, voltage
device/policy and the rail group after the live VID duty is inserted, thermal
channels, clock domains/points, and the new GP104 FLL and frequency-controller
groups. The clock-program group also matches at every stable field. The test
accepts optional `GP104_BOARD_ROM`, `GP104_STOCK_RAIL_GROUP`,
`GP104_STOCK_FLL_GROUP`, `GP104_STOCK_CONTROL_GROUP`, and
`GP104_STOCK_PROGRAM_GROUP` paths to reproduce these comparisons without
committing NVIDIA firmware or board ROM.

Runtime clock changes remain disabled. The thermal device group has eleven
populated bytes absent from the current GP107 serializer. The 580.178.04
mmiotrace shows the driver writing them individually after clearing the group,
in each of three independent initialization cycles. All three groups are
byte-identical; no other thermal device bytes differ from the serializer.

| Group offsets | Row offsets | Stock value | Observation |
| --- | --- | --- | --- |
| `0x16` | `0x06` | `0x01` | One-byte explicit write |
| `0x1a` | `0x0a` | `0x0004` | Two-byte explicit write |
| `0x1e..0x21` | `0x0e..0x11` | `0xffffffff` | Two `0xffff` writes |
| `0x22..0x25` | `0x12..0x15` | `0x000175f1` | Two byte writes, then a two-byte write |
| `0x26..0x27` | `0x16..0x17` | `0x02a8` | Two-byte explicit write |

The local raw PROM contains no little-endian `0x000175f1` literal, and the
stock trace shows no relevant thermal MMIO read between this group's clear
and upload. The live debugger capture below established that these values
come from a reused RM pseudo-stack slot, not a board calibration table. Do not
encode the observed GTX 1070 values as generic GP104 policy.
`GP104_STOCK_THERMAL_DEVICE_GROUP` can point the offline test at
any of the three reconstructed group images to check all 1040 bytes. They are
kept as ignored build artifacts under
`build/loom-smollm2/gtx1070-clocks/stock-linux/captures/traced/` with SHA-256
`618f26182740fdbc1004ff0bd35b69e908973217daef84e5e789b697806cda2c`.

The local 580.178.04 `nv-kernel.o_binary` narrows the host path: `_nv016186rm`
(`.text+0xa79980`) serializes the thermal GPU device's extended fields from
object offsets `0xe8..0xf8` to PMU row offsets `0x06..0x16` with the exact
store widths seen in the trace. `_nv058995rm` (`.text+0xa79c10`) copies those
same fields into the object. `_nv013051rm` (`.text+0x2a2900`) passes a parsed
type-one device record to that copy routine. Its short-record path writes the
type but does not initialize stack bytes corresponding to object offsets
`0xe8..0xf8`; the captured ROM's device records have a three-byte stride.
The runtime path was confirmed on the GTX 1070 in the saved stock Linux guest
using QEMU's debugger. At `_nv013051rm+0x13`, before its first store to the
local record, RM pseudo-stack bytes `rbp+0x128..0x13b` already held
`01 00 00 00 04 00 00 00 ff ff ff ff f1 75 01 00 a8 02 00 00`.
The decoded table header was `0x10, 4, 3, 4`. At `_nv013051rm+0x129`, just
before the call to `_nv059431rm`, the bytes were unchanged. A breakpoint in
`_nv058995rm` showed that same stack address as the copy source, and a
breakpoint in `_nv016186rm` showed the same bytes in the object immediately
before serialization to the GPU aperture. Here `%rbp` points into RM's
scratch arena; the Linux kernel stack is at `%rsp`. The short BIOS record
does not supply the extended fields, so the serializer inherits whatever
occupies those scratch bytes. The `0xffffffff` and `0x000175f1` words
have a precise last writer. `_nv059396rm` (`.text+0xa66640`) calls
`_nv059089rm` (`.text+0xa66580`). The live scratch slot held
`0x00000030, 0x00000000` before that call and
`0xffffffff, 0x000175f1` on return. Within `_nv059089rm`, the change
occurred in its first call to `_nv049786rm` (`.text+0x73b90`): the
caller passes null `%rsi`, so `_nv049786rm` takes its null-argument
logging path and calls variadic `_nv047869rm` (`.text+0x195b0`).
At `.text+0x195d5`, that logger saves `%r8` with
`movq %r8, 0x40(%rbp)`. `_nv059089rm` and the logger subtract `0x10`
and `0x50` from the RM pseudo-stack pointer, making that destination exactly
the thermal source slot at the outer frame's `rbp-0x20`.
`_nv049786rm` does not set `%r8` for the log call; the observed
`0x000175f1ffffffff` is incidental register content saved as a
variadic argument, not a thermal value. Both words were consequently
already present at `_nv059030rm` (`.text+0xa788f0`) entry.
The `0x02a8` word was zero at that entry, then appeared while
`_nv059030rm` began; its caller `_nv059433rm` (`.text+0xa78060`) explicitly
passes `0x2a8` in `%edx`. This gives a call-site provenance for that word,
but not a thermal or VBIOS meaning. The earlier origin of `%r8` itself
is irrelevant to thermal serialization; none of these inherited bytes
should become GP104 policy.

The clock-program comparison excludes alignment padding at byte `0x0f` of
each record and four spare slave-slot bytes (`0x5f`, `0x63`, `0x67`, `0x6b`).
The latter vary between two stock initialization cycles on this card, so they
are not encoded as board policy.

The adapter must derive the active FLL mask from
hardware, upload and check all groups, evaluate the signed PMU curve, verify
the voltage and clock readbacks, and restore the baseline before PMU detach.
The reusable parsers in this branch do not themselves issue PMU RPCs. Loom's
GP104 adapter uses them to build the board asset. On the same GTX 1070, that
adapter uploaded 16 groups, including thermal policy `0x24` and fan groups
`0x16` and `0x17`, and obtained successful load replies. The stock Linux
BAR3 trace maps the PMU surface at an additional `0xa000` offset; Loom uses
surface-relative locations `0x3cae0`, `0x10650`, and `0x11060` for those
three groups. Replaying the trace addresses directly halted the PMU.

Loom then requested the captured P0 GPC clock and measured about 1,480 MHz
SM under load, versus about 607 MHz before the request. A continuous GPU
load heated the sensor from 39 to 56 C; the PMU increased fan PWM drive
from 21.0% to 34.1%. During four minutes of cooldown, temperature fell
from 53 to 50 C and drive fell from 33.6% to 28.7%. The cooler object's
`pwm_inverted` bit is set, so drive is the inverse of the observed PWM
high-time percentage. The tachometer is disabled and RPM was not measured.
The Loom guest's P0 request remains fixed during idle. Its final matched
SmolLM2 decode ran at 89.83 tokens/s versus 76.54 tokens/s before the clock
request, with the same eight token IDs. The Loom guest adapter, trace
extractor, and benchmark artifacts live in the osdev tree.
