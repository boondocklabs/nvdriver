/* SPDX-License-Identifier: MIT */
/* Only the Rust assembly template after the marker enters the module. */
#include <linux/bug.h>

#ifndef ARCH_WARN_ASM
#ifdef CONFIG_DEBUG_BUGVERBOSE
#define NV_RS_WARN_LOCATION ".long {file} - .\n.short {line}\n"
#else
#define NV_RS_WARN_LOCATION ""
#endif

#ifdef CONFIG_X86_64
#define ARCH_WARN_ASM(file, line, flags, size) \
    "1: ud2\n.pushsection __bug_table,\"aw\"\n" \
    "2: .long 1b - .\n" NV_RS_WARN_LOCATION \
    ".short {flags}\n.org 2b + {size}\n.popsection\n"
#define ARCH_WARN_REACHABLE ASM_REACHABLE
#else
#define ARCH_WARN_ASM(file, line, flags, size) \
    ".pushsection __bug_table,\"aw\"\n.balign 4\n" \
    ".long 1f - .\n" NV_RS_WARN_LOCATION \
    ".short {flags}\n.balign 4\n.popsection\n" \
    "1: brk " __stringify(BUG_BRK_IMM) "\n"
#define ARCH_WARN_REACHABLE ""
#endif
#endif

#ifdef NV_RS_UVM_BUG_ASM
#define NV_RS_TRAP_REACHABLE ""
#else
#define NV_RS_TRAP_REACHABLE ARCH_WARN_REACHABLE
#endif

// Cut here.
crate::uvm_platform::concat_warn_asm!("/* {size} */\n" ARCH_WARN_ASM("{file}", "{line}", "{flags}", "{size}") NV_RS_TRAP_REACHABLE)
