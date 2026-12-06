# SPDX-License-Identifier: MIT

ifneq ($(nv_rs_uvm_inline_dma),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_inline_dma
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_UVM_INLINE_DMA
ifeq ($(CONFIG_ARM64),y)
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|dummy_dma_ops
else
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|dma_ops
ifeq ($(CONFIG_AMD_MEM_ENCRYPT)$(CONFIG_PRINTK),yy)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_legacy_sme_warn
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|sme_active|sme_me_mask|_?dev_warn
ifneq ($(shell grep -A3 '^static inline bool sme_active' $(srctree)/include/linux/mem_encrypt.h | grep -F 'return !!sme_me_mask;'),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_legacy_sme_inline
endif
ifeq ($(shell grep -ls 'void _dev_warn' $(wildcard $(srctree)/include/linux/dev_printk.h $(srctree)/include/linux/device.h)),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_legacy_dev_warn
endif
endif
endif
endif
ifneq ($(nv_rs_uvm_inline_vmalloc),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_inline_vmalloc
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_UVM_INLINE_VMALLOC
ifneq ($(nv_rs_uvm_vmalloc_dynamic),)
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_UVM_VMALLOC_DYNAMIC
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_dynamic_vmalloc
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|vmalloc_base
ifneq ($(and $(nv_rs_uvm_variable_depth),$(filter y,$(CONFIG_X86_5LEVEL))),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_vmalloc_runtime_depth
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_UVM_VMALLOC_RUNTIME_DEPTH
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|pgdir_shift
endif
endif
endif

# Allocation entry points changed with allocation profiling, slab buckets and alignment.
nv_rs_uvm_slab_headers := $(srctree)/include/linux/mm.h $(srctree)/include/linux/slab.h
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_KMALLOC_PARTITION_RANDOM)),--cfg nv_rs_uvm_partition_random)
ifeq ($(CONFIG_KMALLOC_PARTITION_TYPED),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_partition_typed
NV_RS_UVM_PLATFORM_CPPFLAGS += $(filter -falloc-token-%,$(KBUILD_CFLAGS))
endif
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void *kvmalloc_node_noprof' $(nv_rs_uvm_slab_headers)),--cfg nv_rs_kvmalloc_noprof)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void *__kvmalloc_node_noprof' $(nv_rs_uvm_slab_headers)),--cfg nv_rs_kvmalloc_internal)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'define kvmalloc_node_align_noprof' $(nv_rs_uvm_slab_headers)),--cfg nv_rs_kvmalloc_aligned)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void *alloc_pages_exact_noprof' $(srctree)/include/linux/gfp.h),--cfg nv_rs_alloc_pages_noprof)
ifeq ($(CONFIG_PREEMPT_RT),y)
NV_RS_BRIDGE_FLAGS += --cfg CONFIG_PREEMPT_RT
NV_RS_BRIDGE_FLAGS += $(if $(nv_rs_uvm_mutex_rt_split),--cfg nv_rs_mutex_split)
NV_RS_BRIDGE_FLAGS += $(if $(nv_rs_uvm_mutex_rt_legacy),--cfg nv_rs_mutex_rt_legacy)
else
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void mutex_init_generic' $(nv_rs_uvm_mutex_header)),--cfg nv_rs_mutex_split)
endif
NV_RS_BRIDGE_FLAGS += $(foreach config,SLAB_BUCKETS DEBUG_LOCK_ALLOC DEBUG_VIRTUAL,$(if $(filter y,$(CONFIG_$(config))),--cfg CONFIG_$(config)))
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -ls '^extern struct workqueue_struct \*system_percpu_wq;' $(srctree)/include/linux/workqueue.h),--cfg nv_rs_system_percpu_wq)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -ls '^void timer_init_key' $(srctree)/include/linux/timer.h),--cfg nv_rs_timer_init_key)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsE '^void init_timer_key.*unsigned int flags,' $(srctree)/include/linux/timer.h),--cfg nv_rs_timer_legacy)
ifeq ($(CONFIG_LOCKDEP),y)
ifeq ($(shell grep -lsF 'void lockdep_init_map_type' $(srctree)/include/linux/lockdep.h),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_work_lockdep_legacy
NV_RS_UVM_PLATFORM_CPPFLAGS += -DNV_RS_WORK_LOCKDEP_LEGACY
endif
endif
NV_RS_BRIDGE_FLAGS += $(foreach config,LOCKDEP DEBUG_OBJECTS_WORK GENERIC_IOMAP,$(if $(filter y,$(CONFIG_$(config))),--cfg CONFIG_$(config)))
ifeq ($(CONFIG_ARM64)$(CONFIG_TRACE_MMIO_ACCESS),yy)
ifneq ($(CONFIG_GENERIC_IOMAP),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_trace_mmio
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|__tracepoint_rwmmio_(post_)?(read|write)|log_(post_)?(read|write)_mmio
endif
endif
ifeq ($(CONFIG_MEM_ALLOC_PROFILING),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_alloc_profile
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_SMP)),--cfg CONFIG_SMP)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'pcpu_hot' $(srctree)/arch/x86/include/asm/current.h),--cfg nv_rs_uvm_pcpu_hot)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF '.counters = NULL };' $(srctree)/include/linux/alloc_tag.h),--cfg nv_rs_uvm_layout_alloc_tags)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)),--cfg CONFIG_ARCH_MODULE_NEEDS_WEAK_PER_CPU)
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|current_task|pcpu_hot|_shared_alloc_tag
# Older alloc_hooks_tag always publishes a task tag and keeps the key private.
nv_rs_uvm_profile_key := $(shell grep -A7 -F '#define alloc_hooks_tag' $(srctree)/include/linux/alloc_tag.h | grep -F 'if (mem_alloc_profiling_enabled())')
ifneq ($(nv_rs_uvm_profile_key),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_profile_key
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|mem_alloc_profiling_key
endif
ifeq ($(CONFIG_MEM_ALLOC_PROFILING_DEBUG)$(CONFIG_BUG),yy)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_alloc_profile_warn
nv_rs_uvm_warn := y
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|__warn_printk
endif
endif
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|(__kvmalloc_node_noprof|kvmalloc_node(_noprof)?|kvfree|__mutex_init|__mutex_rt_init|__mutex_do_init|__rt_mutex_init|rt_mutex_base_init|mutex_(rt_)?init_(generic|lockdep)|_?mutex_(lock(_nested)?|unlock)|__virt_to_phys|__phys_addr|memstart_addr|page_offset_base|is_vmalloc_addr|vmalloc_to_pfn|alloc_pages_exact(_noprof)?|free_pages_exact|nv_rs_uvm_bridge_set_tsg_bar0|ioread32|iowrite32|dma_set_(coherent_)?mask|system_(percpu_)?wq|(init_timer|timer_init)_key|__init_work|lockdep_init_map(_type)?|delayed_work_timer_fn|queue_delayed_work_on|(cancel_delayed_work_sync|flush_delayed_work)|__x86_indirect_thunk_[a-z0-9]+)

# The compiler emits only the layout markers used to generate Rust constants.
ifeq ($(CONFIG_GCC_PLUGIN_RANDSTRUCT),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_gcc_randstruct
nv_rs_uvm_layout_bindgen := -DNV_RS_UVM_GCC_LAYOUT_BINDGEN
targets += uvm_gcc_layout.rs
clean-files += uvm_gcc_layout.rs.s uvm_gcc_layout.rs.tmp
export NV_RS_UVM_GCC_LAYOUT := $(abspath $(obj)/uvm_gcc_layout.rs)
quiet_cmd_uvm_gcc_layout = UVMLAYOUT $@
      cmd_uvm_gcc_layout = $(CC) $(c_flags) $(NV_RS_UVM_PLATFORM_CPPFLAGS) -x c -S $< -o $@.s && \
            sed -nE 's/^[[:space:]]*\.ascii "->([A-Z0-9_]+) [$$\#]?([0-9]+) .*"/pub const \1: usize = \2;/p' $@.s >$@.tmp && \
            test -s $@.tmp && mv -f $@.tmp $@ && rm -f $@.s
nv_rs_uvm_gcc_plugin := $(wildcard $(objtree)/scripts/gcc-plugins/randomize_layout_plugin.so)
$(obj)/uvm_gcc_layout.rs: $(src)/uvm_gcc_layout.h $(nv_rs_uvm_gcc_plugin) FORCE
	$(call if_changed_dep,uvm_gcc_layout)
$(obj)/uvm_bridge_leaf.o: $(obj)/uvm_gcc_layout.rs
endif

targets += uvm_platform_bindings.rs
export NV_RS_UVM_PLATFORM_BINDINGS := $(abspath $(obj)/uvm_platform_bindings.rs)
quiet_cmd_uvm_platform_bindgen = UVMBIND $@
      cmd_uvm_platform_bindgen = "$(BINDGEN)" "$(src)/uvm_platform_bindings.h" --output "$@" \
            --no-layout-tests --no-doc-comments --no-rustfmt-bindings --use-core \
            --ctypes-prefix core::ffi --rust-target 1.85 --rust-edition 2024 --wrap-unsafe-ops \
            --allowlist-type '^(mutex|lock_class_key|delayed_work|workqueue_struct|kernel_param|tracepoint|alloc_tag|static_key)$$' --allowlist-var '^(NV_RS_.*|system_(percpu_)?wq|param_ops_bool)$$' \
            --allowlist-function '^(_?mutex_(lock(_nested)?|unlock)|mutex_(rt_)?init_(generic|lockdep)|__mutex_init|__mutex_rt_init|__mutex_do_init|__rt_mutex_init|rt_mutex_base_init|_*kvmalloc_node(_noprof)?|kvfree|vmalloc_to_pfn|is_vmalloc_addr|alloc_pages_exact(_noprof)?|free_pages_exact|(init_timer|timer_init)_key|__init_work|lockdep_init_map(_type)?|delayed_work_timer_fn|queue_delayed_work_on|cancel_delayed_work_sync|flush_delayed_work|ioread32|iowrite32|dma_set_(coherent_)?mask)$$' \
            --blocklist-type '^(device|module)$$' --raw-line 'type device = core::ffi::c_void; type module = core::ffi::c_void;' \
            --depfile "$(depfile)" -- --target=$(NV_RS_UVM_BINDGEN_TARGET) \
            $(LINUXINCLUDE) $(KBUILD_CPPFLAGS) $(NV_RS_UVM_PLATFORM_CPPFLAGS) $(nv_rs_bridge_randstruct_cflags) $(nv_rs_uvm_layout_bindgen) -fms-extensions -fno-builtin -D__BINDGEN__ -DMODULE -w -x c
$(obj)/uvm_platform_bindings.rs: $(src)/uvm_platform_bindings.h $(nv_rs_bridge_randstruct_seed) FORCE
	$(call if_changed_dep,uvm_platform_bindgen)
