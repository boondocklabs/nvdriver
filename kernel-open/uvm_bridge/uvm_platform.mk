# SPDX-License-Identifier: MIT

# Allocation entry points changed with allocation profiling, slab buckets and alignment.
nv_rs_uvm_slab_headers := $(srctree)/include/linux/mm.h $(srctree)/include/linux/slab.h
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void *kvmalloc_node_noprof' $(nv_rs_uvm_slab_headers)),--cfg nv_rs_kvmalloc_noprof)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void *__kvmalloc_node_noprof' $(nv_rs_uvm_slab_headers)),--cfg nv_rs_kvmalloc_internal)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'define kvmalloc_node_align_noprof' $(nv_rs_uvm_slab_headers)),--cfg nv_rs_kvmalloc_aligned)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void *alloc_pages_exact_noprof' $(srctree)/include/linux/gfp.h),--cfg nv_rs_alloc_pages_noprof)
NV_RS_BRIDGE_FLAGS += $(if $(shell grep -lsF 'void mutex_init_generic' $(srctree)/include/linux/mutex.h),--cfg nv_rs_mutex_split)
NV_RS_BRIDGE_FLAGS += $(foreach config,SLAB_BUCKETS DEBUG_LOCK_ALLOC DEBUG_VIRTUAL,$(if $(filter y,$(CONFIG_$(config))),--cfg CONFIG_$(config)))
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|(__kvmalloc_node_noprof|kvmalloc_node(_noprof)?|kvfree|__mutex_init|mutex_init_(generic|lockdep)|mutex_(lock|unlock)|__virt_to_phys|__phys_addr|memstart_addr|page_offset_base|is_vmalloc_addr|vmalloc_to_pfn|alloc_pages_exact(_noprof)?|free_pages_exact|nv_rs_uvm_bridge_set_tsg_bar0)

targets += uvm_platform_bindings.rs
export NV_RS_UVM_PLATFORM_BINDINGS := $(abspath $(obj)/uvm_platform_bindings.rs)
quiet_cmd_uvm_platform_bindgen = UVMBIND $@
      cmd_uvm_platform_bindgen = "$(BINDGEN)" "$(src)/uvm_platform_bindings.h" --output "$@" \
            --no-layout-tests --no-doc-comments --no-rustfmt-bindings --use-core \
            --ctypes-prefix core::ffi --rust-target 1.85 --rust-edition 2024 \
            --allowlist-type '^(mutex|lock_class_key)$$' --allowlist-var '^NV_RS_.*' \
            --allowlist-function '^(mutex_(lock|unlock|init_generic|init_lockdep)|__mutex_init|_*kvmalloc_node(_noprof)?|kvfree|vmalloc_to_pfn|is_vmalloc_addr|alloc_pages_exact(_noprof)?|free_pages_exact)$$' \
            --depfile "$(depfile)" -- --target=$(NV_RS_UVM_BINDGEN_TARGET) \
            $(LINUXINCLUDE) $(KBUILD_CPPFLAGS) -fms-extensions -fno-builtin -D__BINDGEN__ -DMODULE -w -x c
$(obj)/uvm_platform_bindings.rs: $(src)/uvm_platform_bindings.h FORCE
	$(call if_changed_dep,uvm_platform_bindgen)
