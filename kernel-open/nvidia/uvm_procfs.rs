// SPDX-License-Identifier: MIT

//! Stock-compatible non-debug UVM diagnostics (SD-113). Registration and
//! publication use RM then UVM. Readers do not take either lock. Removal
//! can wait for a user copy indefinitely, so a worker owns retired entries.

use core::{
    ffi::c_void,
    mem::{offset_of, MaybeUninit},
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};
use kernel::{
    bindings as b,
    ffi::{c_char, c_ulong},
    static_lock_class,
    types::Opaque,
};

use super::{with_node, RmapiGuard, UvmGuard};
use crate::nv_rs_core::uvm::{
    gpu_slots::{GpuSlots, Pending, Publication, PARENT_SLOTS},
    procfs::{self, EntryNames, GpuInfo, INFO_TEXT_MAX},
};
use crate::rmapi_proc_native::{proc_create_single_data, proc_remove};
use crate::uvm_node::{gpu_id_of_uuid, with_parent_slots};

#[allow(non_camel_case_types, dead_code, unused_imports)]
mod fs {
    use kernel::bindings::*;
    include!(env!("NV_RS_FS_BINDINGS"));
}

type Dir = *mut b::proc_dir_entry;
const DIR_MODE: b::umode_t = b::S_IFDIR as b::umode_t | 0o555;
const _: () = assert!(PARENT_SLOTS <= u32::BITS as usize);

// Exported Linux APIs missing from kernel::bindings on 7.3.
#[allow(improper_ctypes)]
unsafe extern "C" {
    fn vfs_path_lookup(
        root: *mut b::dentry,
        mnt: *mut b::vfsmount,
        name: *const c_char,
        flags: u32,
        result: *mut b::path,
    ) -> i32;
    fn proc_mkdir_mode(name: *const c_char, mode: b::umode_t, parent: Dir) -> Dir;
    fn proc_symlink(name: *const c_char, parent: Dir, target: *const c_char) -> Dir;
}

/// Every mount shares the proc entries. Use PID 1's root even inside a
/// chroot or private mount namespace. Linux 7.3 gives init_task a nullfs root.
fn tree_exists() -> bool {
    // SAFETY: RCU pins the PID lookup until we hold a task reference. The
    // task lock protects task->fs and the exclusive seqlock read matches
    // get_fs_root(). Pin the path before releasing either lock.
    unsafe {
        b::rcu_read_lock();
        let pid = b::find_pid_ns(1, &raw mut b::init_pid_ns);
        let task = b::pid_task(pid, b::pid_type_PIDTYPE_PID);
        if !task.is_null() {
            b::get_task_struct(task);
        }
        b::rcu_read_unlock();
        if task.is_null() {
            return false;
        }
        let lock = &raw mut (*task).alloc_lock;
        b::spin_lock(lock);
        let fs = (*task).fs.cast::<fs::fs_struct>();
        let root = if fs.is_null() {
            None
        } else {
            let seq = &raw mut (*fs).seq.lock;
            b::spin_lock(seq);
            let path = (*fs).root;
            b::path_get(&path);
            b::spin_unlock(seq);
            Some(path)
        };
        b::spin_unlock(lock);
        b::put_task_struct(task);
        let Some(root) = root else { return false };
        let mut path = MaybeUninit::uninit();
        let rc = vfs_path_lookup(
            root.dentry,
            root.mnt,
            c"proc/driver/nvidia-uvm".as_ptr().cast(),
            0,
            path.as_mut_ptr(),
        );
        b::path_put(&root);
        if rc == 0 {
            b::path_put(path.as_ptr());
        }
        rc == 0
    }
}

/// A module already past COMING may not have created its tree yet. Only
/// actual modules are in the kset, not our compatibility symlink.
fn stock_present() -> bool {
    // SAFETY: Our module is live. The kobject reference pins its containing
    // module_kobject through the state read, even across a GOING notification.
    unsafe {
        let modules = b::__this_module.mkobj.kobj.kset;
        if modules.is_null() {
            return false;
        }
        let obj = b::kset_find_obj(modules, c"nvidia_uvm".as_ptr().cast());
        if obj.is_null() {
            return false;
        }
        let mk = obj
            .byte_sub(offset_of!(b::module_kobject, kobj))
            .cast::<b::module_kobject>();
        let module = (*mk).mod_;
        let present = !module.is_null()
            && ptr::read_volatile(&raw const (*module).state) != b::module_state_MODULE_STATE_GOING;
        b::kobject_put(obj);
        present
    }
}

#[cfg(CONFIG_NUMA)]
fn local_memory_node() -> i32 {
    // numa_mem_id() reads the local memory node on memoryless systems
    // and the CPU's NUMA node elsewhere. A migration may change the
    // answer immediately afterwards, as for dev_to_node().
    // SAFETY: raw_smp_processor_id gives a valid index into the kernel's
    // permanent per-CPU offsets, and the per-CPU node is a single int.
    unsafe {
        let cpu = b::raw_smp_processor_id() as usize;
        let offset = ptr::read_volatile(&raw const b::__per_cpu_offset[cpu]);
        #[cfg(CONFIG_HAVE_MEMORYLESS_NODES)]
        let node = &raw const b::numa_mem;
        #[cfg(not(CONFIG_HAVE_MEMORYLESS_NODES))]
        let node = &raw const b::numa_node;
        ptr::read_volatile(node.wrapping_byte_add(offset))
    }
}

fn closest_node(gpu_id: u32) -> i32 {
    use crate::rmapi_ioctl_native::rmapi_device_state::nv_rs_rmapi_gpu_device_get;
    let dev = nv_rs_rmapi_gpu_device_get(gpu_id);
    if dev.is_null() {
        return b::NUMA_NO_NODE;
    }
    // SAFETY: The RM lookup returned a device reference. Read both
    // attributes before dropping it, including for integrated GPUs.
    unsafe {
        #[cfg(CONFIG_NUMA)]
        let node = {
            let node = ptr::read_volatile(&raw const (*dev).numa_node);
            if node == b::NUMA_NO_NODE && !ptr::eq((*dev).bus, &raw const b::pci_bus_type) {
                local_memory_node()
            } else {
                node
            }
        };
        #[cfg(not(CONFIG_NUMA))]
        let node = if ptr::eq((*dev).bus, &raw const b::pci_bus_type) {
            b::NUMA_NO_NODE
        } else {
            0
        };
        b::put_device(dev);
        node
    }
}

// Reader data lives outside Tree so borrowing the tree for an unrelated
// registration cannot alias the record held by a concurrent info read.
// Only retained changes between publication and completion of proc_remove.
struct Record {
    id: u32,
    uuid: [u8; 16],
    node: i32,
    retained: AtomicU64,
}

static mut INFO: [Record; PARENT_SLOTS] = [const {
    Record {
        id: 0,
        uuid: [0; 16],
        node: -1,
        retained: AtomicU64::new(0),
    }
}; PARENT_SLOTS];

unsafe extern "C" fn show(seq: *mut b::seq_file, _: *mut c_void) -> i32 {
    // SAFETY: proc_create_single_data installs the initialized static record.
    // No reuse until proc_remove has joined all readers of this info file.
    let record = unsafe { &*(*seq).private.cast::<Record>() };
    let info = GpuInfo {
        id_value: record.id,
        uuid: record.uuid,
        retained_count: record.retained.load(Ordering::Relaxed),
        closest_cpu_numa_node: record.node,
    };
    let mut text = [0u8; INFO_TEXT_MAX];
    let len = procfs::format_gpu_info(&info, &mut text);
    // SAFETY: seq is the callback's open file and len counts initialized bytes.
    unsafe { b::seq_write(seq, text.as_ptr().cast(), len) };
    0
}

#[derive(Clone, Copy)]
struct Entries {
    parent: Dir,
    id_link: Dir,
    instance_link: Dir,
}

impl Entries {
    const EMPTY: Self = Self {
        parent: ptr::null_mut(),
        id_link: ptr::null_mut(),
        instance_link: ptr::null_mut(),
    };
}

pub(crate) struct Tree {
    root: Dir,
    gpus: Dir,
    entries: [Entries; PARENT_SLOTS],
    names: EntryNames,
    generation: u64,
    foreign: bool,
    yielding: bool,
    live: u32,
    dying: u32,
    dying_root: Dir,
    deferred_from: usize,
}

static mut TREE: Tree = Tree {
    root: ptr::null_mut(),
    gpus: ptr::null_mut(),
    entries: [Entries::EMPTY; PARENT_SLOTS],
    names: EntryNames::EMPTY,
    generation: 0,
    foreign: false,
    yielding: false,
    live: 0,
    dying: 0,
    dying_root: ptr::null_mut(),
    deferred_from: PARENT_SLOTS,
};

/// # Safety
/// The caller holds the UVM lock and no other borrow of TREE.
pub(crate) unsafe fn with_tree<R>(f: impl FnOnce(&mut Tree) -> R) -> R {
    // SAFETY: All access to TREE is serialized by the UVM lock.
    f(unsafe { &mut *ptr::addr_of_mut!(TREE) })
}

/// Check the path without holding driver locks. If the tree changed
/// during lookup, the path we saw might have been our own old tree.
pub(super) fn registration_guards() -> Result<(UvmGuard, RmapiGuard), i32> {
    let mut checked = None;
    loop {
        let guards = with_node(true)?;
        // SAFETY: Both guards are held and the borrow ends before lookup.
        let tree = unsafe { &mut *ptr::addr_of_mut!(TREE) };
        if tree.live != 0 {
            return Ok(guards);
        }
        let generation = tree.generation;
        if let Some((seen, exists)) = checked {
            if seen == generation {
                tree.foreign = exists;
                return Ok(guards);
            }
        }
        drop(guards);
        checked = Some((generation, tree_exists()));
    }
}

impl Tree {
    fn retiring(&self) -> bool {
        self.dying != 0 || !self.dying_root.is_null()
    }

    fn publication_due(&self) -> bool {
        self.deferred_from < PARENT_SLOTS && !self.retiring() && !self.yielding
    }

    fn retire_root(&mut self) {
        self.dying_root = core::mem::replace(&mut self.root, ptr::null_mut());
        self.gpus = ptr::null_mut();
        self.generation = self.generation.wrapping_add(1);
        queue_reap();
    }

    fn yield_tree(&mut self) {
        self.yielding = true;
        if self.live != 0 {
            self.dying |= self.live;
            self.live = 0;
            self.retire_root();
            // SAFETY: Stock notification and exit both hold the UVM lock.
            unsafe { with_parent_slots(GpuSlots::unpublish_all) };
        }
    }

    fn create_root(&mut self) -> bool {
        if self.foreign || self.yielding || stock_present() {
            kernel::pr_info_once!("Skipping built-in UVM procfs while another driver owns it\n");
            return false;
        }
        // SAFETY: No live or retiring root. Procfs copies each NUL-terminated
        // name and the root remains valid until the reap worker removes it.
        unsafe {
            self.root = proc_mkdir_mode(
                c"driver/nvidia-uvm".as_ptr().cast(),
                DIR_MODE,
                ptr::null_mut(),
            );
            if !self.root.is_null() {
                self.generation = self.generation.wrapping_add(1);
                self.gpus = proc_mkdir_mode(c"gpus".as_ptr().cast(), DIR_MODE, self.root);
                if !self.gpus.is_null()
                    && !proc_mkdir_mode(c"cpu".as_ptr().cast(), DIR_MODE, self.root).is_null()
                {
                    return true;
                }
                self.retire_root();
            }
        }
        kernel::pr_warn_once!("Cannot create built-in UVM procfs, continuing GPU registration\n");
        false
    }

    fn create_entries(&mut self, gpu: Pending, gpu_id: u32) -> bool {
        let slot = gpu.slot;
        let names = &mut self.names;
        names.write(slot as u8, &gpu.uuid);
        let entry = &mut self.entries[slot];
        // SAFETY: This GPU owns a free parent slot under UVM. No reader
        // remains in it. EntryNames guarantees all strings terminate. Each
        // directory stays live until the worker removes its parent.
        unsafe {
            let record = &raw mut INFO[slot];
            record.write(Record {
                id: procfs::gpu_id_value(slot as u8),
                uuid: gpu.uuid,
                node: closest_node(gpu_id),
                retained: AtomicU64::new(gpu.count),
            });
            entry.parent = proc_mkdir_mode(names.parent_dir.as_ptr().cast(), DIR_MODE, self.gpus);
            if entry.parent.is_null() {
                return false;
            }
            let dir = proc_mkdir_mode(names.gpu_dir.as_ptr().cast(), DIR_MODE, entry.parent);
            if dir.is_null() {
                return false;
            }
            let target = names.link_target.as_ptr().cast();
            entry.id_link = proc_symlink(names.id_link.as_ptr().cast(), self.gpus, target);
            if entry.id_link.is_null() {
                return false;
            }
            entry.instance_link =
                proc_symlink(names.instance_link.as_ptr().cast(), self.gpus, target);
            !entry.instance_link.is_null()
                && !proc_create_single_data(
                    c"info".as_ptr().cast(),
                    0o444,
                    dir,
                    show,
                    record.cast(),
                )
                .is_null()
        }
    }
}

impl Publication for Tree {
    fn publish(&mut self, gpu: Pending, gpu_id: u32) -> bool {
        let slot = gpu.slot;
        if slot >= PARENT_SLOTS || self.live & (1 << slot) != 0 {
            return false;
        }
        if self.retiring() {
            self.deferred_from = self.deferred_from.min(slot);
            return false;
        }
        if self.live == 0 && !self.create_root() {
            return false;
        }
        self.live |= 1 << slot;
        if self.create_entries(gpu, gpu_id) {
            return true;
        }
        self.remove(slot);
        kernel::pr_warn_once!("Cannot create GPU procfs entries, continuing GPU registration\n");
        false
    }

    fn set_retained(&mut self, slot: usize, count: u64) {
        if slot < PARENT_SLOTS && self.live & (1 << slot) != 0 {
            // SAFETY: A live slot has a published record. Concurrent
            // readers access only the atomic count and immutable fields.
            unsafe { INFO[slot].retained.store(count, Ordering::Relaxed) };
        }
    }

    fn remove(&mut self, slot: usize) {
        if slot >= PARENT_SLOTS || self.live & (1 << slot) == 0 {
            return;
        }
        self.set_retained(slot, 0);
        self.live &= !(1 << slot);
        self.dying |= 1 << slot;
        if self.live == 0 {
            self.retire_root();
        } else {
            queue_reap();
        }
    }
}

static mut REAP: Opaque<b::work_struct> = Opaque::uninit();

fn work() -> *mut b::work_struct {
    Opaque::cast_into(&raw const REAP)
}

fn queue_reap() {
    // SAFETY: init prepares the static work before registration. The
    // notifier remains registered until all outstanding work has drained.
    unsafe {
        b::queue_work_on(
            b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            b::system_percpu_wq,
            work(),
        );
    }
}

fn locked<R>(f: impl FnOnce(&mut Tree) -> R) -> R {
    let _uvm = UvmGuard::lock();
    // SAFETY: Acquired the UVM lock here, excluding all other tree users.
    unsafe { with_tree(f) }
}

unsafe extern "C" fn reap(_: *mut b::work_struct) {
    let (dying, root) = locked(|tree| (tree.dying, tree.dying_root));
    let mut remaining = dying;
    while remaining != 0 {
        let slot = remaining.trailing_zeros() as usize;
        remaining &= remaining - 1;
        let entries = locked(|tree| core::mem::replace(&mut tree.entries[slot], Entries::EMPTY));
        // SAFETY: The single reap worker now owns these entries. proc_remove
        // accepts null and recursively removes the subdirectory and info.
        unsafe {
            proc_remove(entries.instance_link);
            proc_remove(entries.id_link);
            proc_remove(entries.parent);
        }
    }
    // SAFETY: No new publication is possible with a dying root and
    // concurrent retirements after this snapshot queue their own pass.
    unsafe { proc_remove(root) };
    let generation = locked(|tree| {
        tree.dying &= !dying;
        if tree.dying_root == root {
            tree.dying_root = ptr::null_mut();
        }
        tree.generation = tree.generation.wrapping_add(1);
        tree.publication_due().then_some(tree.generation)
    });
    if let Some(generation) = generation {
        publish_deferred(generation);
    }
}

fn publish_deferred(generation: u64) {
    let exists = tree_exists();
    let _guards = with_node(false).expect("uninterruptible UVM lock");
    // SAFETY: Both locks are held through UUID revalidation and publication.
    unsafe {
        with_tree(|tree| {
            if !tree.publication_due() {
                return;
            }
            if tree.live == 0 {
                if generation != tree.generation {
                    return;
                }
                tree.foreign = exists;
            }
            // Consume the request before publication. If partial creation
            // fails, only later slots schedule a retry after removal. A
            // persistent failure therefore cannot keep the worker busy.
            let from = core::mem::replace(&mut tree.deferred_from, PARENT_SLOTS);
            with_parent_slots(|slots| {
                slots.publish_pending(tree, from, |uuid| gpu_id_of_uuid(uuid))
            });
        });
    }
}

static mut NOTIFIER: b::notifier_block = b::notifier_block {
    notifier_call: Some(module_event),
    next: ptr::null_mut(),
    priority: 0,
};
static mut WATCHING: bool = false;

unsafe extern "C" fn module_event(
    _: *mut b::notifier_block,
    event: c_ulong,
    data: *mut c_void,
) -> i32 {
    // SAFETY: Module notifications supply a live module with a terminated name.
    let name =
        unsafe { core::ffi::CStr::from_ptr((*data.cast::<b::module>()).name.as_ptr().cast()) };
    if !crate::nv_rs_core::le::idx::eq(name.to_bytes(), b"nvidia_uvm") {
        return 0;
    }
    match event as b::module_state {
        b::module_state_MODULE_STATE_GOING => locked(|tree| tree.yielding = false),
        b::module_state_MODULE_STATE_COMING => {
            let pending = locked(|tree| {
                tree.yield_tree();
                tree.retiring()
            });
            // Stock must find the path free before its init. Do not hold
            // the UVM or RM lock while waiting for readers.
            if pending {
                // SAFETY: Work is initialized before registering this callback.
                unsafe { b::flush_work(work()) };
            }
        }
        _ => {}
    }
    0
}

/// # Safety
/// Called once after the UVM lock is initialized and before misc_register.
pub(super) unsafe fn init() {
    // SAFETY: Both objects have static storage. Work precedes notification.
    unsafe {
        b::init_work_with_key(
            work(),
            Some(reap),
            false,
            c"nv_rs_uvm_proc_reap".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        WATCHING = b::register_module_notifier(&raw mut NOTIFIER) == 0;
        if !WATCHING {
            kernel::pr_warn!("Cannot watch nvidia_uvm, a later stock module load may fail\n");
        }
    }
}

/// # Safety
/// Called once after init, with no driver locks held and no new opens possible.
pub(super) unsafe fn shutdown() {
    locked(|tree| {
        tree.deferred_from = PARENT_SLOTS;
        tree.yield_tree();
    });
    // SAFETY: No new registrations. The notifier may still wait for this
    // work during stock module load and must remain installed until it ends.
    unsafe {
        b::flush_work(work());
        if WATCHING {
            b::unregister_module_notifier(&raw mut NOTIFIER);
            WATCHING = false;
        }
    }
}
