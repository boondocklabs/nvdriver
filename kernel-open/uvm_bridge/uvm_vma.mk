# SPDX-License-Identifier: MIT

nv_rs_vma_mmap_headers := $(wildcard $(srctree)/include/linux/mm.h $(srctree)/include/linux/mmap_lock.h)
nv_rs_vma_mm_types := $(srctree)/include/linux/mm_types.h

ifneq ($(CONFIG_PER_VMA_LOCK),y)
nv_rs_uvm_rust_vma := y
else
# Match the mmap write assertion in the installed VMA helper. Older
# headers with other debug assertions continue to use the C helper.
nv_rs_vma_mm_assert := $(shell sed -nE '/^static .*(__is_vma_write_locked|__vma_raw_mm_seqnum)/,/^}/p' \
    $(nv_rs_vma_mmap_headers) | grep -F 'mmap_assert_write_locked(vma->vm_mm);')
nv_rs_vma_rwsem_assert := $(and $(nv_rs_vma_mm_assert),$(shell grep -lsF 'rwsem_assert_held_write(&mm->mmap_lock);' $(nv_rs_vma_mmap_headers)))
ifneq ($(shell grep -ls '^int __vma_start_write[^,]*, int state' $(nv_rs_vma_mmap_headers)),)
nv_rs_uvm_vma_kind := state
else ifeq ($(filter-out $(if $(nv_rs_vma_rwsem_assert),y),$(filter y,$(CONFIG_DEBUG_VM) $(CONFIG_LOCKDEP))),)
ifneq ($(shell grep -ls '^int __vma_start_write.*unsigned int mm_lock_seq' $(nv_rs_vma_mmap_headers)),)
nv_rs_uvm_vma_kind := seq_state
else ifneq ($(shell grep -ls '^void __vma_start_write.*unsigned int mm_lock_seq' $(nv_rs_vma_mmap_headers)),)
nv_rs_uvm_vma_kind := seq
else ifneq ($(shell grep -ls 'struct vma_lock[[:space:]]*[*]vm_lock;' $(nv_rs_vma_mm_types)),)
nv_rs_uvm_vma_kind := rwsem
endif
endif

ifneq ($(nv_rs_uvm_vma_kind),)
nv_rs_uvm_rust_vma := y
NV_RS_BRIDGE_FLAGS += --cfg CONFIG_PER_VMA_LOCK --cfg nv_rs_vma_$(nv_rs_uvm_vma_kind)
NV_RS_UVM_PLATFORM_CPPFLAGS += $(if $(shell grep -ls 'seqcount_t[[:space:]]*mm_lock_seq;' $(nv_rs_vma_mm_types)),-DNV_RS_UVM_VMA_SEQCOUNT)
NV_RS_UVM_PLATFORM_CPPFLAGS += $(if $(filter rwsem,$(nv_rs_uvm_vma_kind)),-DNV_RS_UVM_VMA_RWSEM)
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|__vma_start_write|down_write|up_write
ifneq ($(and $(nv_rs_vma_rwsem_assert),$(filter y,$(CONFIG_BUG))),)
nv_rs_uvm_warn := y
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_vma_write_assert
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_UVM_VMA_WRITE_ASSERT
ifeq ($(CONFIG_LOCKDEP),y)
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|debug_locks|lock_is_held_type
endif
endif
endif
endif

ifeq ($(nv_rs_uvm_rust_vma),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_vma_standalone
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_UVM_VMA_BINDGEN
endif
