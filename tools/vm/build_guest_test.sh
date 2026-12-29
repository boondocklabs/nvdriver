#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
OUT="$ROOT/target/vm-module"
mkdir -p "$OUT"

KBUILD_JOBS=${NV_RS_KBUILD_JOBS:-$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)}
case "$KBUILD_JOBS" in
    ''|*[!0-9]*|0*)
        echo "error: NV_RS_KBUILD_JOBS must be a positive integer: $KBUILD_JOBS" >&2
        exit 2
        ;;
esac

# Serialize concurrent guest module builds sharing $OUT (mirrors build_initramfs.sh).
# Only reuse or publish receipts when exclusive lock ownership is established.
LOCK_HELD=0
if [ -d "/proc/$$/fd" ] && command -v flock >/dev/null 2>&1; then
    exec 9>>"$OUT/.build.lock"
    while :; do
        if flock -n 9; then
            if [ "/proc/$$/fd/9" -ef "$OUT/.build.lock" ]; then
                LOCK_HELD=1
                break
            fi
            exec 9>>"$OUT/.build.lock"
        else
            sleep 1
        fi
    done
else
    # The shell keeps the open file description locked after Python exits.
    exec 9>>"$OUT/.build.lock"
    python3 -c 'import fcntl; fcntl.flock(9, fcntl.LOCK_EX)'
    [ "/proc/$$/fd/9" -ef "$OUT/.build.lock" ] || exit 1
fi

cleanup_tmp() {
    rm -f \
        "$OUT/.hash.$$.tmp" \
        "$OUT/.hash.$$.list" \
        "$OUT/libnv_rs_abi.rlib.tmp.$$" \
        "$OUT/libnv_rs_core.rlib.tmp.$$" \
        "$OUT/rust_backing.o_binary.tmp.$$" \
        "$OUT/.libnv_rs_abi.receipt.tmp.$$" \
        "$OUT/.libnv_rs_core.receipt.tmp.$$" \
        "$OUT/.rust_backing.receipt.tmp.$$" \
        "$OUT/Makefile.tmp.$$"
}
trap cleanup_tmp EXIT
trap 'cleanup_tmp; exit 129' HUP
trap 'cleanup_tmp; exit 130' INT
trap 'cleanup_tmp; exit 143' TERM

copy_if_changed() {
    src=$1
    dst=$2
    if [ ! -f "$dst" ] || ! cmp -s "$src" "$dst"; then
        cp "$src" "$dst"
    fi
}

cp "$ROOT/kernel-open/nvidia/gpu_owner.h" "$ROOT/kernel-open/nvidia/gpu_owner_native.rs" "$ROOT/kernel-open/nvidia/gpu_owner_params.rs" "$ROOT/kernel-open/nvidia/gpu_owner_log.rs" "$ROOT/kernel-open/nvidia/gpu_runtime_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/firmware_store_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/pci_adapter.h" "$ROOT/kernel-open/nvidia/pci_adapter_native.rs" "$ROOT/kernel-open/nvidia/pci_bar_native.rs" "$ROOT/kernel-open/nvidia/pci_rebar_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/hwmon_adapter.h" "$ROOT/kernel-open/nvidia/hwmon_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/scheduling_adapter.h" "$ROOT/kernel-open/nvidia/scheduling_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/clock_adapter.h" "$ROOT/kernel-open/nvidia/clock_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/clock_store_adapter.h" "$ROOT/kernel-open/nvidia/clock_store_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/thread_adapter.h" "$ROOT/kernel-open/nvidia/thread_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/thread_state_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/acpi_power_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/gsp_native.rs" "$ROOT/kernel-open/nvidia/gsp_acpi.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/dma_adapter.h" "$ROOT/kernel-open/nvidia/dma_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/irq_adapter.h" "$ROOT/kernel-open/nvidia/irq_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/registry_adapter.h" "$ROOT/kernel-open/nvidia/registry_native.rs" "$ROOT/kernel-open/nvidia/registry_params.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/nano_timer_adapter.h" "$ROOT/kernel-open/nvidia/nano_timer_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/event_work_adapter.h" "$ROOT/kernel-open/nvidia/event_work_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/software_manager_adapter.h" "$ROOT/kernel-open/nvidia/software_manager_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/rom_fw_adapter.h" "$ROOT/kernel-open/nvidia/rom_fw_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/rom_buffer.h" "$ROOT/kernel-open/nvidia/rom_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/rom_acpi_adapter.h" "$ROOT/kernel-open/nvidia/rom_acpi_native.rs" "$ROOT/kernel-open/nvidia/uvm_memory_native.rs" "$ROOT/kernel-open/nvidia/uvm_page_native.rs" "$ROOT/kernel-open/nvidia/page_ref.rs" "$ROOT/kernel-open/nvidia/page_layout.rs" "$ROOT/kernel-open/nvidia/uvm_dma_native.rs" "$OUT/"
cp "$ROOT/tests/vm/uvm_guest_native.rs" "$OUT/"
mkdir -p "$OUT/uvm_page_native"
cp "$ROOT/kernel-open/nvidia/page_ref.rs" "$ROOT/kernel-open/nvidia/page_layout.rs" "$OUT/uvm_page_native/"
cp "$ROOT/src/nvidia/kernel/entry_gate.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/modeset_dma.rs" "$ROOT/kernel-open/nvidia-modeset/nv_rs_kms_abi.h" "$OUT/"
cp "$ROOT/kernel-open/nvidia/p2p_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/gpu_bridge.h" "$ROOT/kernel-open/nvidia/system_memory_bridge.h" "$ROOT/tests/vm/gpu_close_fault_native.rs" "$OUT/"
# RM API control node: the production adapter, driven from guest userspace.
cp "$ROOT/kernel-open/nvidia/rmapi_proc_native.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/page_cache.rs" "$ROOT/kernel-open/nvidia/kms_pages.rs" "$OUT/"
cp "$ROOT/kernel-open/nvidia/rmapi_cpu_native.rs" "$ROOT/kernel-open/nvidia/rmapi_task_native.rs" "$ROOT/kernel-open/nvidia/rmapi_params_native.rs" "$ROOT/kernel-open/nvidia/rmapi_ioctl_native.rs" "$ROOT/kernel-open/nvidia/rmapi_nice.rs" "$ROOT/kernel-open/nvidia/rmapi_file.rs" "$ROOT/kernel-open/nvidia/rmapi_device_state.rs" "$ROOT/kernel-open/nvidia/rmapi_pci_node.rs" "$ROOT/kernel-open/nvidia/rmapi_platform_mmap.rs" "$ROOT/kernel-open/nvidia/rmapi_proc_gpu.rs" "$ROOT/kernel-open/nvidia/rmapi_proc_prio.rs" "$ROOT/kernel-open/nvidia/rmapi_userd.rs" "$ROOT/kernel-open/nvidia/rmapi_mmio.rs" "$ROOT/kernel-open/nvidia/rmapi_system_view.rs" "$ROOT/kernel-open/nvidia/rmapi_external.rs" "$ROOT/kernel-open/nvidia/rmapi_pages.rs" "$ROOT/kernel-open/nvidia/rmapi_host_dma.rs" "$ROOT/kernel-open/nvidia/rmapi_pins.rs" "$ROOT/kernel-open/nvidia/rmapi_kernel_init.rs" "$ROOT/kernel-open/nvidia/rmapi_globals.rs" "$ROOT/kernel-open/nvidia/rmapi_trace.rs" "$ROOT/kernel-open/nvidia/rmapi_mmap.rs" "$ROOT/kernel-open/nvidia/rmapi_node.h" "$ROOT/kernel-open/nvidia/uvm_node.h" "$ROOT/kernel-open/nvidia/dmabuf_native.rs" "$ROOT/kernel-open/nvidia/dmabuf_p2p.h" "$ROOT/kernel-open/nvidia/ioctl_envelope.rs" "$OUT/"
cp "$ROOT/tests/vm/gp100_profile.rs" "$ROOT/tests/vm/edu_page_batch.rs" "$OUT/"
cp "$ROOT/tests/vm/edu_scheduling.rs" "$ROOT/tests/vm/edu_irq_fixture.rs" "$ROOT/tests/vm/edu_pci_memory.rs" "$ROOT/tests/vm/edu_pci_config.rs" "$ROOT/tests/vm/edu_gsp_services.rs" "$ROOT/tests/vm/edu_probe.rs" "$ROOT/tests/vm/edu_gpu_lifetime.rs" "$ROOT/tests/vm/edu_lifetime_report.rs" "$ROOT/tests/vm/edu_rom_fw_types.rs" "$ROOT/tests/vm/edu_module_native.rs" "$ROOT/tests/vm/edu_fixtures.rs" "$ROOT/tests/vm/edu_hwmon_fixture.rs" "$ROOT/tests/vm/edu_uvm_ledger.rs" "$ROOT/tests/vm/edu_rmapi_memory.rs" "$ROOT/tests/vm/rom_fw_test.rs" "$ROOT/tests/vm/rom_fw_test.h" "$OUT/"
cp "$ROOT/tests/vm/rom_cpu_test_native.rs" "$ROOT/tests/vm/fault_word_test.rs" "$ROOT/tests/vm/fault_word_test.h" "$OUT/"
cp "$ROOT/tests/dma-mock/page_table_oracle_native.rs" "$OUT/"
export NV_RS_PAGE_TABLE_ORACLE_FIELDS="$OUT/page-table-fields.rs"
python3 "$ROOT/tools/generate_page_table_oracle.py" "$OUT/page_table_oracle_native.rs" "$NV_RS_PAGE_TABLE_ORACLE_FIELDS" \
    "$ROOT/abi/mmu/volta_dev_mmu.h" "$ROOT/abi/mmu/gp100_dev_ram.h" "$ROOT/abi/mmu/gv100_dev_ram.h"
cd "$ROOT"
# Match the output-tree and source-tree selectors in utils.mk.
KERNEL_SOURCES=${KERNEL_SOURCES:-${KDIR:-${SYSSRC:-/lib/modules/${KERNEL_UNAME:-$(uname -r)}/build}}}
KERNEL_BUILD=${KERNEL_OUTPUT:-${SYSOUT:-$KERNEL_SOURCES}}
# Treat an exported empty RUSTC like an unset one, as the shell builder did.
export RUSTC=${RUSTC:-$(command -v rustc || printf '%s/.cargo/bin/rustc' "${HOME:-}")}
# Do not let outer Make command-line assignments or -e replace the selected
# compiler and derived flags. The resolver is a single, independent target.
# Export the kernel selector rather than passing a Make assignment, which
# would strip leading whitespace. The resolver freezes both paths literally.
KERNEL_OUTPUT="$KERNEL_BUILD" MAKEFLAGS= MFLAGS= MAKEOVERRIDES= make --no-print-directory -f "$ROOT/tools/vm/guest_rust.mk" flags
# Preserve the already selected compiler; command substitution would strip
# trailing newlines from an explicit executable name.
RUSTFLAGS=$(cat "$OUT/rust-flags.txt")
RUSTC_BOOTSTRAP=$(cat "$OUT/rust-bootstrap.txt")
export RUSTC_BOOTSTRAP

"$RUSTC" --edition=2024 -D warnings -C opt-level=1 -C target-feature=+crt-static \
    "$ROOT/tests/vm/rmapi_user_test.rs" -o "$OUT/rmapi_user_test"
# Content-hashed receipts skip unchanged guest Rust compiles while staying safe
# under git checkout (backwards mtimes), flag/toolchain changes, and fixture trees
# without src/ (tests/vm/test_guest_module_build.py).
RUSTC_VER=$("$RUSTC" -vV 2>/dev/null) || RUSTC_VER=
# The archive tools follow AR and NM, as they do in src/nvidia/Makefile. GNU nm cannot list
# the Rust LTO members of the backing archive when the LLVM plugin it loads is older than
# rustc's LLVM; NM=llvm-nm (for example the one in rustup's llvm-tools component) can.
AR=${AR:-ar}
NM=${NM:-nm}
BINUTILS_VER=""
BINUTILS_READY=1
for _tool in "$AR" "$NM" ld objcopy; do
    _tpath=$(command -v "$_tool" 2>/dev/null || true)
    # The whole output: llvm tools print the same banner line for every release and the
    # version below it.
    if [ -z "$_tpath" ] || ! _tver=$("$_tool" --version 2>&1) || [ -z "$_tver" ]; then
        BINUTILS_READY=0
        break
    fi
    BINUTILS_VER="${BINUTILS_VER}${_tool}=${_tpath}|${_tver}
"
done
unset _tool _tpath _tver
HASH_READY=0
if [ "$LOCK_HELD" = 1 ] && [ -n "$RUSTC_VER" ] && [ -d src/common/abi/src ] && [ -d src/nvidia/src ] && [ -d src/nvidia/kernel ] && command -v sha256sum >/dev/null 2>&1; then
    HASH_READY=1
fi

hash_files() {
    h_tmp="$OUT/.hash.$$.tmp"
    h_list="$OUT/.hash.$$.list"
    rm -f "$h_tmp" "$h_list"
    printf '%s\n%s\n%s\n' "$RUSTC" "$RUSTC_VER" "$RUSTFLAGS" > "$h_tmp"
    "$@" > "$h_list"
    if [ ! -s "$h_list" ]; then
        rm -f "$h_tmp" "$h_list"
        return 1
    fi
    LC_ALL=C sort "$h_list" >> "$h_tmp"
    h_out=$(sha256sum "$h_tmp")
    rm -f "$h_tmp" "$h_list"
    printf '%s\n' "${h_out%% *}"
}

receipt_matches() {
    artifact=$1
    receipt=$2
    in_hash=$3
    [ "$HASH_READY" = 1 ] && [ -n "$in_hash" ] && [ -f "$artifact" ] && [ -f "$receipt" ] || return 1
    r_out=$(sha256sum "$artifact")
    printf '%s %s\n' "$in_hash" "${r_out%% *}" | cmp -s - "$receipt"
}

write_receipt() {
    artifact=$1
    receipt=$2
    in_hash=$3
    post_hash=$4
    if [ "$HASH_READY" = 1 ] && [ -n "$in_hash" ] && [ "$in_hash" = "$post_hash" ] && [ -f "$artifact" ]; then
        r_out=$(sha256sum "$artifact")
        printf '%s %s\n' "$in_hash" "${r_out%% *}" > "$receipt.tmp.$$"
        mv -f "$receipt.tmp.$$" "$receipt"
    fi
}

abi_inputs() {
    find src/common/abi/src/ -type f \( -name '*.rs' -o -name '*.bin' \) -exec sha256sum -- {} +
}
core_inputs() {
    sha256sum -- "$OUT/libnv_rs_abi.rlib"
    find src/nvidia/src/ -type f \( -name '*.rs' -o -name '*.bin' \) -exec sha256sum -- {} +
}
backing_inputs() {
    printf '%s' "$BINUTILS_VER"
    sha256sum -- "$OUT/libnv_rs_abi.rlib" "$OUT/libnv_rs_core.rlib" tools/prepare_kernel_archive.py tools/vm/build_guest_test.sh
    find src/nvidia/kernel/ tests/vm/ -type f \( -name '*.rs' -o -name '*.bin' \) -exec sha256sum -- {} +
}

ABI_RECEIPT="$OUT/.libnv_rs_abi.receipt"
abi_pre=""
if [ "$HASH_READY" = 1 ]; then
    abi_pre=$(hash_files abi_inputs)
fi
if ! receipt_matches "$OUT/libnv_rs_abi.rlib" "$ABI_RECEIPT" "$abi_pre"; then
    rm -f "$ABI_RECEIPT" "$OUT/libnv_rs_abi.rlib.tmp.$$"
    "$RUSTC" $RUSTFLAGS --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$OUT/libnv_rs_abi.rlib.tmp.$$"
    if [ -f "$OUT/libnv_rs_abi.rlib.tmp.$$" ]; then
        mv -f "$OUT/libnv_rs_abi.rlib.tmp.$$" "$OUT/libnv_rs_abi.rlib"
    fi
    if [ "$HASH_READY" = 1 ]; then
        write_receipt "$OUT/libnv_rs_abi.rlib" "$ABI_RECEIPT" "$abi_pre" "$(hash_files abi_inputs)"
    fi
fi

CORE_RECEIPT="$OUT/.libnv_rs_core.receipt"
core_pre=""
if [ "$HASH_READY" = 1 ] && [ -f "$OUT/libnv_rs_abi.rlib" ]; then
    core_pre=$(hash_files core_inputs)
fi
if ! receipt_matches "$OUT/libnv_rs_core.rlib" "$CORE_RECEIPT" "$core_pre"; then
    rm -f "$CORE_RECEIPT" "$OUT/libnv_rs_core.rlib.tmp.$$"
    "$RUSTC" $RUSTFLAGS --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$OUT/libnv_rs_abi.rlib" -o "$OUT/libnv_rs_core.rlib.tmp.$$"
    if [ -f "$OUT/libnv_rs_core.rlib.tmp.$$" ]; then
        mv -f "$OUT/libnv_rs_core.rlib.tmp.$$" "$OUT/libnv_rs_core.rlib"
    fi
    if [ "$HASH_READY" = 1 ] && [ -f "$OUT/libnv_rs_abi.rlib" ]; then
        write_receipt "$OUT/libnv_rs_core.rlib" "$CORE_RECEIPT" "$core_pre" "$(hash_files core_inputs)"
    fi
fi

BACKING_RECEIPT="$OUT/.rust_backing.receipt"
backing_pre=""
if [ "$HASH_READY" = 1 ] && [ "$BINUTILS_READY" = 1 ] && [ -f "$OUT/libnv_rs_abi.rlib" ] && [ -f "$OUT/libnv_rs_core.rlib" ]; then
    backing_pre=$(hash_files backing_inputs)
fi
if ! receipt_matches "$OUT/rust_backing.o_binary" "$BACKING_RECEIPT" "$backing_pre"; then
    rm -f "$BACKING_RECEIPT" "$OUT/rust_backing.o_binary.tmp.$$"
    "$RUSTC" $RUSTFLAGS --crate-name vm_rust_backing --crate-type=staticlib -C lto=fat tests/vm/rust_backing.rs --extern nv_rs_abi="$OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$OUT/libnv_rs_core.rlib" -L dependency="$OUT" -o "$OUT/libvm_rust_backing.a"
    python3 "$ROOT/tools/prepare_kernel_archive.py" "$OUT/libvm_rust_backing.a" "$OUT/libvm_rust_backing.kernel.a" --ar "$AR" --nm "$NM"
    ld -r --gc-sections --whole-archive "$OUT/libvm_rust_backing.kernel.a" --no-whole-archive -u vm_rust_backing -u vm_rust_backing_size -u vm_rust_backing_align -u vm_gpu_lease_size -u vm_gpu_lease_acquire -u vm_gpu_lease_ready -u vm_gpu_lease_drop -u vm_gpu_registers_size -u vm_gpu_registers_acquire -u vm_gpu_registers_read -u vm_gpu_registers_write -u vm_gpu_registers_drop -u vm_gpu_locked_size -u vm_gpu_locked_acquire -u vm_cold_msi_config -u vm_gpu_locked_read -u vm_gpu_locked_write -u vm_gpu_locked_drop -u vm_gpu_waited_acquire -u vm_native_memory -u vm_gpu_registry_probe -u vm_gpu_registry_removed -u vm_nano_timer -u vm_os_event -u vm_device_software -u vm_first_open_cpu_state -u vm_software_manager_init -u vm_software_manager_shutdown -u vm_nano_size -u vm_nano_hold -u vm_nano_removed -u vm_host_services -u vm_host_irq_services -u vm_thread_state -u nv_rs_gpu_state_size -u nv_rs_gpu_state_align -u nv_rs_gpu_prepare_owned -u nv_rs_gpu_set_probe_identity -u nv_rs_gpu_first_open -u nv_rs_gpu_registry_publish -u nv_rs_gpu_registry_retire -u nv_rs_gpu_mark_removed -u nv_rs_gpu_release_driver -u nv_rs_gpu_retry_cleanup -u nv_rs_gpu_retry_gp100_hbm_restore -u nv_rs_gpu_close -u nv_rs_sysmem_state_size -u nv_rs_sysmem_state_align -u nv_rs_sysmem_prepare -u nv_rs_sysmem_allocate -u nv_rs_sysmem_close -u nv_rs_uvm_dma_find -u nv_rs_uvm_dma_insert -u nv_rs_uvm_dma_pop_cpu -u nv_rs_uvm_dma_detach_dev -u nv_rs_uvm_dma_pop_detached_batch -u nv_rs_uvm_dma_pop_batch -u nv_rs_uvm_dma_release_storage -u nv_rs_rmapi_state_size -u nv_rs_rmapi_state_align -u nv_rs_rmapi_init -u nv_rs_rmapi_gpu_add -u nv_rs_rmapi_gpu_remove -u nv_rs_rmapi_gpu_minor -u nv_rs_rmapi_gpu_uuid -u nv_rs_rmapi_gpu_open -u nv_rs_rmapi_attach_register_count -u nv_rs_rmapi_attach_register -u nv_rs_rmapi_gpu_needs_registers -u nv_rs_rmapi_gpu_attach_registers -u nv_rs_rmapi_set_host_bridge -u nv_rs_rmapi_set_cpu_info -u nv_rs_rmapi_set_force_p2p -u nv_rs_rmapi_set_gsp_abi -u nv_rs_rmapi_set_driver_version -u nv_rs_rmapi_set_strict_version_check -u nv_rs_rmapi_get_driver_version -u nv_rs_rmapi_gpu_release -u nv_rs_rmapi_register_fd -u nv_rs_rmapi_prepare -u nv_rs_rmapi_nested_plan -u nv_rs_rmapi_execute -u nv_rs_rmapi_os_desc_request -u nv_rs_rmapi_rollback_os_desc -u nv_rs_rmapi_drain_uvm_unpins -u nv_rs_rmapi_reserve_build_version -u nv_rs_rmapi_finish_build_version -u nv_rs_rmapi_copy_fault -u nv_rs_rmapi_close -u nv_rs_ga10x_set_power_source -u nv_rs_ga10x_set_aux_power_state -u nv_rs_ga10x_nvpcf_event -u nv_rs_rmapi_rc_recover_fault -u nv_rs_gpu_nice_set_policy -u nv_rs_gpu_nice_get_policy -u nv_rs_gpu_nice_refresh_fallbacks -u nv_rs_gpu_nice_get_row -u nv_rs_gpu_nice_active_count -u nv_rs_gpu_nice_has_tracked -u nv_rs_gpu_nice_list_pids -u nv_rs_gpu_nice_query_pid -u nv_rs_gpu_nice_preview_nice -u nv_rs_gpu_nice_set_pid -u nv_rs_gpu_nice_sync_pid -u nv_rs_gpu_nice_drain -u nv_rs_gpu_nice_desktop_comm -u nv_rs_gpu_nice_copy_custom_comms -u nv_rs_alloc_reg_can_admit -u nv_rs_alloc_reg_insert -u nv_rs_alloc_reg_find -u nv_rs_alloc_reg_retain -u nv_rs_alloc_reg_retain_ptr -u nv_rs_alloc_reg_mark_freed_and_put -u nv_rs_alloc_reg_put_token -u nv_rs_alloc_reg_put_ptr -u nv_rs_alloc_reg_for_each -u nv_rs_alloc_reg_total_pages -u nv_rs_alloc_reg_pop_any -u nv_rs_alloc_reg_release_storage -u nv_rs_dma_reg_find -u nv_rs_dma_reg_insert -u nv_rs_dma_reg_pop_for_alloc -u nv_rs_dma_reg_pop_for_dev -u nv_rs_file_map_insert_alloc -u nv_rs_file_map_insert_alloc_edu -u nv_rs_file_map_insert_io -u nv_rs_file_map_insert_io_scatter -u nv_rs_file_map_get -u nv_rs_file_map_take -u nv_rs_file_map_remove -u nv_rs_gpu_slot_activate -u nv_rs_gpu_slot_deactivate -u nv_rs_gpu_slot_is_live_gen -u nv_rs_gpu_slot_set_numa -u nv_rs_gpu_slot_validate_bar0 -u nv_rs_gpu_slot_validate_bar1 -u nv_rs_modeset_register_gpu -u nv_rs_modeset_unregister_gpu -u nv_rs_modeset_retire_gpu -u nv_rs_rmapi_gpu_external_client -u nv_rs_sysmem_pool_push -u nv_rs_sysmem_pool_pop_batch -u nv_rs_sysmem_pool_pop_for_trim -u nv_rs_sysmem_pool_len -u nv_rs_sysmem_pool_release_storage -u edu_sysmem_make_noncached -u nv_rs_sysmem_may_release -u nv_rs_pinned_area_bytes -u nv_rs_pinned_range_cache -u nv_rs_pinned_sources_add -u nv_rs_rmapi_resolve_dmabuf_object -u nv_rs_rmapi_dmabuf_unpin -u nv_rs_rmapi_prepare_alloc -u nv_rs_uvm_dma_bits_for_boot0 -u nv_rs_alloc_reg_charge_extra -u nv_rs_alloc_reg_charge_map -u nv_rs_alloc_reg_charge_shared -u nv_rs_alloc_reg_pool_popped -u nv_rs_alloc_reg_pool_trim_target_fresh -u nv_rs_alloc_reg_release_charge -u nv_rs_alloc_reg_reserve -u nv_rs_alloc_reg_reserve_map -u nv_rs_alloc_reg_reserved_pages -u nv_rs_alloc_reg_return_map_charge -u nv_rs_alloc_reg_uncharge_extra -u nv_rs_alloc_reg_uncharge_shared -u nv_rs_alloc_reg_unreserve -u nv_rs_alloc_reg_unreserve_map -u nv_rs_dma_reg_for_each_alloc -u nv_rs_dma_reg_remove -u nv_rs_alloc_reg_abandon -u nv_rs_alloc_reg_retain_any -u nv_rs_dma_reg_can_admit -u nv_rs_dma_reg_mark_needs_sync -u nv_rs_dma_reg_clear_needs_sync -u nv_rs_dma_reg_has_any_needs_sync -u nv_rs_dma_reg_slot_len -u nv_rs_dma_reg_entry_at \
-u nv_rs_gpu_pm_retry_dma_leases -u nv_rs_gpu_is_diagnostic_only -u nv_rs_gpu_retry_gv100_p0_restore -u nv_rs_dma_reg_entry_at -u nv_rs_gpu_pm_has_resume_failed -u nv_rs_gpu_pm_is_runtime_suspended -u nv_rs_gpu_pm_is_suspended -u nv_rs_uvm_dma_bits_for_boot0 -u nv_rs_rmapi_nested_copy_out -u nv_rs_rmapi_params_copy_out -o "$OUT/rust_backing.o_binary.tmp.$$"
    # --strip-debug: with -C lto=fat the object carries core's DWARF, which pahole cannot encode
    # when the kernel builds module BTF (same failure #42 fixed for the production module).
    objcopy --strip-debug --remove-section=.llvmbc --remove-section=.llvmcmd --remove-section=.eh_frame --remove-section=.eh_frame_hdr --remove-section=.gcc_except_table "$OUT/rust_backing.o_binary.tmp.$$"
    if [ -f "$OUT/rust_backing.o_binary.tmp.$$" ]; then
        mv -f "$OUT/rust_backing.o_binary.tmp.$$" "$OUT/rust_backing.o_binary"
    fi
    if [ -n "$backing_pre" ]; then
        write_receipt "$OUT/rust_backing.o_binary" "$BACKING_RECEIPT" "$backing_pre" "$(hash_files backing_inputs)"
    fi
fi

# Kbuild resolves the physical module directory, which can be outside the checkout.
copy_if_changed "$ROOT/kernel-open/compat_probes.mk" "$OUT/compat_probes.mk"
cat > "$OUT/Makefile.tmp.$$" <<'MAKEFILE'
include $(src)/compat_probes.mk
rustflags-y += --check-cfg='cfg(nv_rs_unified, nv_rs_edu_guest, test, MODULE)' \
    --check-cfg='cfg(CONFIG_ACPI, CONFIG_COMMON_CLK, CONFIG_DEBUG_LOCK_ALLOC, CONFIG_DEBUG_SPINLOCK, CONFIG_EVENT_TRACING, CONFIG_HWMON, CONFIG_IOMMU_API, CONFIG_PREEMPT_RT, CONFIG_RESET_CONTROLLER, CONFIG_X86, CONFIG_X86_PAT)' \
    --check-cfg='cfg(CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU, CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU_ALL, CONFIG_ARCH_HAS_SYNC_DMA_FOR_DEVICE, CONFIG_DMA_API_DEBUG, CONFIG_DMA_NEED_SYNC, CONFIG_SWIOTLB)'
obj-m += nv_rs_edu_test.o
nv_rs_edu_test-y := edu_module_native.o acpi_power_native.o edu_scheduling.o edu_pci_memory.o edu_fixtures.o edu_uvm_ledger.o edu_rmapi_memory.o dma_native.o irq_native.o clock_native.o modeset_dma.o nano_timer_native.o event_work_native.o rom_native.o rom_acpi_native.o uvm_guest_native.o rom_cpu_test_native.o scheduling_native.o thread_native.o rom_fw_native.o gpu_close_fault_native.o clock_store_native.o software_manager_native.o rmapi_params_native.o rust_backing.o page_table_oracle_native.o
nv_rs_edu_test-y += rmapi_cpu_native.o
RUSTFLAGS_rmapi_cpu_native.o += --check-cfg='cfg(CONFIG_SMP, CONFIG_CPUMASK_OFFSTACK)'
RUSTFLAGS_rmapi_proc_native.o += --cfg nv_rs_rmapi_edu --check-cfg='cfg(nv_rs_rmapi_edu)'
RUSTFLAGS_rmapi_params_native.o += --cfg nv_rs_rmapi_edu --check-cfg='cfg(nv_rs_rmapi_edu)'
NV_RS_COMPILER_HEADER := $(shell sed -n 's/^.define LINUX_COMPILER[[:space:]]*"\(.*\)"$$/\1/p' "$(objtree)/include/generated/compile.h" 2>/dev/null)
export NV_RS_KERNEL_COMPILER := $(if $(NV_RS_COMPILER_HEADER),$(NV_RS_COMPILER_HEADER),$(CC_VERSION_TEXT))
RUSTFLAGS_rmapi_ioctl_native.o += $(NV_RS_PAGE_LAYOUT_RUST_FLAGS) --cfg nv_rs_rmapi_edu --check-cfg='cfg(nv_rs_platform_host, nv_rs_rmapi_edu, CONFIG_ARM64_LPA2, CONFIG_COMPAT, CONFIG_PROC_FS, CONFIG_PREEMPT_RT, CONFIG_SPARSEMEM_VMEMMAP, CONFIG_DMA_API_DEBUG, CONFIG_NEED_SG_DMA_LENGTH, CONFIG_PCI_DOMAINS, CONFIG_PCI_DOMAINS_GENERIC, CONFIG_DEBUG_SPINLOCK)'
RUSTFLAGS_gpu_owner_native.o += --cfg nv_rs_owner_edu --check-cfg='cfg(nv_rs_owner_edu, CONFIG_PCI_IOV)'
RUSTFLAGS_uvm_guest_native.o += $(NV_RS_PAGE_LAYOUT_RUST_FLAGS) --cfg nv_rs_typed_uvm_guest --check-cfg='cfg(nv_rs_typed_uvm_guest, CONFIG_HUGETLB_PAGE_OPTIMIZE_VMEMMAP, CONFIG_DEBUG_PAGE_REF, CONFIG_DEBUG_VM, CONFIG_DEBUG_VIRTUAL, CONFIG_DEBUG_BUGVERBOSE, CONFIG_GENERIC_BUG, CONFIG_JUMP_LABEL)'
RUSTFLAGS_pci_adapter_native.o += $(NV_RS_PCI_RUST_FLAGS) --cfg nv_rs_pci_edu --check-cfg='cfg(CONFIG_ACPI)'
RUSTFLAGS_acpi_power_native.o += --cfg nv_rs_acpi_edu --check-cfg='cfg(nv_rs_acpi_edu)'
RUSTFLAGS_gsp_native.o += --cfg nv_rs_gsp_edu --check-cfg='cfg(nv_rs_gsp_edu)' \
    --check-cfg='cfg(CONFIG_PGTABLE_LEVELS, values("4", "5"))'
RUSTFLAGS_registry_native.o += --check-cfg='cfg(nv_rs_registry_host)'
RUSTFLAGS_edu_pci_memory.o += --check-cfg='cfg(CONFIG_NEED_SG_DMA_LENGTH)'
RUSTFLAGS_edu_uvm_ledger.o += --check-cfg='cfg(CONFIG_DEBUG_VIRTUAL)'
RUSTFLAGS_edu_rmapi_memory.o += --check-cfg='cfg(nv_rs_vm_sync_fput, CONFIG_PCI_DOMAINS)'
ifneq ($(shell test "$(VERSION)" -gt 6 || { test "$(VERSION)" -eq 6 && test "$(PATCHLEVEL)" -ge 6; } && echo y),)
RUSTFLAGS_edu_rmapi_memory.o += --cfg nv_rs_vm_sync_fput
endif
RUSTFLAGS_clock_native.o += --check-cfg='cfg(nv_rs_clock_host)'
RUSTFLAGS_hwmon_native.o += $(NV_RS_HWMON_RUST_FLAGS) --cfg nv_rs_hwmon_guest --check-cfg='cfg(nv_rs_hwmon_guest)'
RUSTFLAGS_edu_scheduling.o += --check-cfg='cfg(CONFIG_TRACE_IRQFLAGS, CONFIG_TRACE_PREEMPT_TOGGLE, CONFIG_DEBUG_PREEMPT, CONFIG_PREEMPT_RT, CONFIG_PREEMPT_COUNT, CONFIG_SMP, CONFIG_DEBUG_SPINLOCK)'
RUSTFLAGS_scheduling_native.o += --check-cfg='cfg(CONFIG_HAS_SEPARATE_PREEMPT_RESCHED_BITS, CONFIG_SMP, CONFIG_XEN_PV, CONFIG_MITIGATION_RETPOLINE, CONFIG_PREEMPT_RT)'
RUSTFLAGS_dma_native.o += --cfg nv_rs_dma_guest --check-cfg='cfg(nv_rs_dma_guest, nv_rs_dma_host)'
RUSTFLAGS_dmabuf_native.o += --cfg nv_rs_dmabuf_guest --check-cfg='cfg(nv_rs_dmabuf_guest)'
RUSTFLAGS_irq_native.o += --cfg nv_rs_irq_guest --check-cfg='cfg(nv_rs_irq_guest, nv_rs_irq_host)'
RUSTFLAGS_rom_native.o += --check-cfg='cfg(nv_rs_rom_host)'
RUSTFLAGS_rom_acpi_native.o += --check-cfg='cfg(nv_rs_rom_fw_host, CONFIG_ACPI)'
RUSTFLAGS_rom_fw_native.o += --cfg nv_rs_rom_fw_vm_fixture --check-cfg='cfg(nv_rs_rom_fw_vm_fixture, nv_rs_rom_fw_host)' \
    --check-cfg='cfg(CONFIG_X86, CONFIG_HAS_DMA, CONFIG_DMA_NEED_SYNC, CONFIG_DMA_API_DEBUG)'
# Keep adapters that share typed Rust state in the same crate as the EDU module.
rustflags-y += --check-cfg='cfg(nv_rs_vm_insert_pages)'
ifneq ($(NV_RS_EDU_FORCE_SCALAR_MMAP),1)
ifneq ($(filter -DNV_RS_HAVE_VM_INSERT_PAGES,$(ccflags-y)),)
RUSTFLAGS_edu_module_native.o += --cfg nv_rs_vm_insert_pages --check-cfg='cfg(CONFIG_HUGETLB_PAGE_OPTIMIZE_VMEMMAP)'
RUSTFLAGS_edu_rmapi_memory.o += --cfg nv_rs_vm_insert_pages
endif
endif
RUSTFLAGS_edu_module_native.o += --cfg nv_rs_edu_gate --check-cfg='cfg(nv_rs_edu_gate)'
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_hwmon_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_pci_adapter_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_gsp_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_p2p_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_thread_state_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_gpu_owner_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_registry_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_dmabuf_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_rmapi_ioctl_native.o)
RUSTFLAGS_edu_module_native.o += $(RUSTFLAGS_rmapi_proc_native.o)
quiet_cmd_rustcopy = RUSTOBJ $@
      cmd_rustcopy = cp $< $@
targets += rust_backing.o
$(obj)/rust_backing.o: $(src)/rust_backing.o_binary FORCE
	$(call if_changed,rustcopy)
MAKEFILE
copy_if_changed "$OUT/Makefile.tmp.$$" "$OUT/Makefile"
rm -f "$OUT/Makefile.tmp.$$"
# clang-built kernels need LLVM=1 for external modules (see utils.mk).
if [ -z "${LLVM+x}" ] && grep -q '^CONFIG_CC_IS_CLANG=y$' "$KERNEL_BUILD/.config" 2>/dev/null; then export LLVM=1; fi
make -C "$KERNEL_BUILD" -j"$KBUILD_JOBS" M="$OUT" modules
KERNEL_OUTPUT="$KERNEL_BUILD" RUSTC="$RUSTC" python3 "$ROOT/tools/vm/verify_rust_guest.py" --build-flags="$RUSTFLAGS"
