/* SPDX-License-Identifier: MIT */
/* Bindgen input for the freestanding bridge's kernel imports. */
#ifndef KBUILD_MODNAME
#define KBUILD_MODNAME "nvidia_rs_uvm_bridge"
#endif
#include <linux/dma-mapping.h>
#ifdef CONFIG_TRACE_MMIO_ACCESS
#include <linux/tracepoint-defs.h>
#endif
#include <linux/io.h>
#include <linux/mm.h>
#include <linux/moduleparam.h>
#include <linux/mutex.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>
#include <linux/workqueue.h>

#ifdef CONFIG_KMALLOC_PARTITION_TYPED
enum {
    NV_RS_UVM_PAGE_ARRAY_TOKEN =
        __builtin_infer_alloc_token((size_t)1, sizeof(u64), GFP_KERNEL, NUMA_NO_NODE),
};
#endif

#ifdef CONFIG_MEM_ALLOC_PROFILING
#include <linux/alloc_tag.h>
#include <linux/sched.h>
#ifndef NV_RS_UVM_GCC_LAYOUT_BINDGEN
enum { NV_RS_TASK_ALLOC_TAG_OFFSET = offsetof(struct task_struct, alloc_tag) };
#endif
#endif

#if defined(CONFIG_BUG) && (defined(NV_RS_UVM_VMA_WRITE_ASSERT) || \
                           defined(NV_RS_UVM_VMA_LEGACY_DEBUG) || defined(CONFIG_MEM_ALLOC_PROFILING_DEBUG))
#include <linux/bug.h>
enum {
    NV_RS_WARN_ENTRY_SIZE = sizeof(struct bug_entry),
    NV_RS_WARN_FLAGS = BUGFLAG_WARNING | BUGFLAG_TAINT(TAINT_WARN),
    NV_RS_WARN_PRINTK_FLAGS = NV_RS_WARN_FLAGS | BUGFLAG_NO_CUT_HERE,
};
#endif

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
    NV_RS_X86_PAGE_OFFSET =
        __builtin_choose_expr(__builtin_constant_p(PAGE_OFFSET), PAGE_OFFSET, 0UL),
#endif
};

/* WORK_STRUCT_NO_POOL can exceed the default enum width. */
enum { NV_RS_WORK_NO_POOL = WORK_STRUCT_NO_POOL };
enum {
    NV_RS_WORK_CPU_UNBOUND = WORK_CPU_UNBOUND,
    NV_RS_TIMER_IRQSAFE = TIMER_IRQSAFE,
#ifndef NV_RS_UVM_GCC_LAYOUT_BINDGEN
    NV_RS_PCI_DEVICE_OFFSET = offsetof(struct pci_dev, dev),
#endif
#if defined(CONFIG_LOCKDEP) && !defined(NV_RS_WORK_LOCKDEP_LEGACY)
    NV_RS_LOCK_WAIT_INV = LD_WAIT_INV,
    NV_RS_LOCK_NORMAL = LD_LOCK_NORMAL,
#endif
};

#ifdef NV_RS_UVM_INLINE_VMALLOC
enum {
#ifdef NV_RS_UVM_VMALLOC_DYNAMIC
#ifdef NV_RS_UVM_VMALLOC_RUNTIME_DEPTH
    NV_RS_VMALLOC_SIZE = VMALLOC_SIZE_TB_L4 << 40,
    NV_RS_VMALLOC_SIZE_L5 = VMALLOC_SIZE_TB_L5 << 40,
#else
    NV_RS_VMALLOC_SIZE = VMALLOC_SIZE_TB << 40,
#endif
#else
    NV_RS_VMALLOC_START = VMALLOC_START,
    NV_RS_VMALLOC_END = VMALLOC_END,
#endif
};
#endif

#if defined(NV_RS_UVM_INLINE_DMA) && !defined(NV_RS_UVM_GCC_LAYOUT_BINDGEN)
enum {
    NV_RS_DMA_OPS_OFFSET = offsetof(struct device, dma_ops),
    NV_RS_DMA_OPS_SIZE = sizeof(struct dma_map_ops),
    NV_RS_DMA_MASK_OFFSET = offsetof(struct device, dma_mask),
    NV_RS_COHERENT_DMA_MASK_OFFSET = offsetof(struct device, coherent_dma_mask),
    NV_RS_DMA_SUPPORTED_OFFSET = offsetof(struct dma_map_ops, dma_supported),
};
#endif

#ifdef CONFIG_ARM64
enum {
    NV_RS_ARM64_DEVICE_LOAD_ACQUIRE = ARM64_WORKAROUND_DEVICE_LOAD_ACQUIRE,
#ifdef ARM64_WORKAROUND_NVIDIA_OLYMPUS_1027
    NV_RS_ARM64_HAS_OLYMPUS_1027 = 1,
    NV_RS_ARM64_OLYMPUS_1027 = ARM64_WORKAROUND_NVIDIA_OLYMPUS_1027,
#else
    NV_RS_ARM64_HAS_OLYMPUS_1027 = 0,
    NV_RS_ARM64_OLYMPUS_1027 = 0,
#endif
};
#endif

#if defined(NV_RS_UVM_VMA_BINDGEN) && defined(CONFIG_PER_VMA_LOCK)
#include <linux/sched.h>

#ifdef CONFIG_PREEMPT_RT
#define NV_RS_MMAP_LOCK_STATE mmap_lock.rwbase.readers.counter
#else
#define NV_RS_MMAP_LOCK_STATE mmap_lock.count.counter
#endif

#ifdef NV_RS_UVM_VMA_WRITE_ASSERT
#if defined(CONFIG_LOCKDEP)
#define NV_RS_MMAP_LOCK_FIELD mmap_lock.dep_map
#else
#define NV_RS_MMAP_LOCK_FIELD NV_RS_MMAP_LOCK_STATE
#ifdef CONFIG_PREEMPT_RT
enum { NV_RS_MMAP_WRITER_BIAS = WRITER_BIAS };
#else
enum { NV_RS_MMAP_WRITER_BIT = RWSEM_WRITER_LOCKED };
#endif
#endif
#ifndef NV_RS_UVM_GCC_LAYOUT_BINDGEN
enum { NV_RS_MMAP_LOCK_CHECK_OFFSET = offsetof(struct mm_struct, NV_RS_MMAP_LOCK_FIELD) };
#endif
#endif

#ifdef NV_RS_UVM_VMA_LEGACY_DEBUG
#if defined(CONFIG_ARM64) && !defined(CONFIG_GENERIC_BUG)
#include <asm/brk-imm.h>
enum { NV_RS_BUG_BRK_IMM = BUG_BRK_IMM };
#endif
#ifndef NV_RS_UVM_GCC_LAYOUT_BINDGEN
enum { NV_RS_MMAP_LOCK_STATE_OFFSET = offsetof(struct mm_struct, NV_RS_MMAP_LOCK_STATE) };
#endif
#ifdef CONFIG_PREEMPT_RT
enum { NV_RS_MMAP_READER_BIAS = READER_BIAS };
#endif
#endif

enum {
    NV_RS_TASK_UNINTERRUPTIBLE = TASK_UNINTERRUPTIBLE,
#ifndef NV_RS_UVM_GCC_LAYOUT_BINDGEN
    NV_RS_VMA_MM_OFFSET = offsetof(struct vm_area_struct, vm_mm),
    NV_RS_VMA_LOCK_SEQ_OFFSET = offsetof(struct vm_area_struct, vm_lock_seq),
#ifdef NV_RS_UVM_VMA_SEQCOUNT
    NV_RS_MM_LOCK_SEQ_OFFSET = offsetof(struct mm_struct, mm_lock_seq.sequence),
#else
    NV_RS_MM_LOCK_SEQ_OFFSET = offsetof(struct mm_struct, mm_lock_seq),
#endif
#ifdef NV_RS_UVM_VMA_RWSEM
    NV_RS_VMA_LOCK_OFFSET = offsetof(struct vm_area_struct, vm_lock),
    NV_RS_VMA_RWSEM_OFFSET = offsetof(struct vma_lock, lock),
#endif
#endif
};
#endif
