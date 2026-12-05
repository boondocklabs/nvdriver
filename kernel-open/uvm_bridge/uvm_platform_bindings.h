/* SPDX-License-Identifier: MIT */
/* Bindgen input for the freestanding bridge's kernel imports. */
#include <linux/mm.h>
#include <linux/mutex.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>

enum {
    NV_RS_PAGE_SHIFT = PAGE_SHIFT,
    NV_RS_GFP_KERNEL = GFP_KERNEL,
    NV_RS_GFP_ZERO = __GFP_ZERO,
    NV_RS_NUMA_NO_NODE = NUMA_NO_NODE,
#ifdef CONFIG_ARM64
    NV_RS_ARM64_VA_BITS = VA_BITS,
#endif
#ifdef CONFIG_X86_64
    NV_RS_X86_STATIC_PAGE_OFFSET = __builtin_constant_p(PAGE_OFFSET),
#endif
};

#ifdef CONFIG_X86_64
enum { NV_RS_X86_PAGE_OFFSET = __PAGE_OFFSET_BASE_L4 };
#endif
