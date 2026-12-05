/* SPDX-License-Identifier: MIT */
/* Ask the active GCC layout plugin for offsets that libclang cannot see. */
#include <linux/kbuild.h>
#include "uvm_platform_bindings.h"
#include "uvm_bridge_exports.h"

static __used void nv_rs_uvm_layout(void)
{
	DEFINE(NV_RS_PCI_DEVICE_OFFSET, NV_RS_PCI_DEVICE_OFFSET);
	OFFSET(NV_RS_UVM_OPS_ISR_OFFSET, UvmOpsUvmEvents, isrTopHalf);
	OFFSET(NV_RS_UVM_EVENTS_ISR_OFFSET, UvmEventsLinux, isrTopHalf);
#ifdef CONFIG_MEM_ALLOC_PROFILING
	DEFINE(NV_RS_TASK_ALLOC_TAG_OFFSET, NV_RS_TASK_ALLOC_TAG_OFFSET);
#endif
#if defined(NV_RS_UVM_VMA_BINDGEN) && defined(CONFIG_PER_VMA_LOCK)
	DEFINE(NV_RS_VMA_MM_OFFSET, NV_RS_VMA_MM_OFFSET);
	DEFINE(NV_RS_VMA_LOCK_SEQ_OFFSET, NV_RS_VMA_LOCK_SEQ_OFFSET);
	DEFINE(NV_RS_MM_LOCK_SEQ_OFFSET, NV_RS_MM_LOCK_SEQ_OFFSET);
#ifdef NV_RS_UVM_VMA_WRITE_ASSERT
	DEFINE(NV_RS_MMAP_LOCK_CHECK_OFFSET, NV_RS_MMAP_LOCK_CHECK_OFFSET);
#endif
#ifdef NV_RS_UVM_VMA_RWSEM
	DEFINE(NV_RS_VMA_LOCK_OFFSET, NV_RS_VMA_LOCK_OFFSET);
	DEFINE(NV_RS_VMA_RWSEM_OFFSET, NV_RS_VMA_RWSEM_OFFSET);
#endif
#endif
}
