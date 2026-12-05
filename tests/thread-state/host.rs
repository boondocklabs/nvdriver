// SPDX-License-Identifier: MIT

//! Host memory, synchronization and simulated task identity for thread-state tests.

use std::{
    alloc::{alloc, alloc_zeroed, dealloc, Layout},
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{
        atomic::{AtomicU32, Ordering},
        LazyLock, Mutex, MutexGuard,
    },
    thread::{self, ThreadId},
};

static STORAGE: LazyLock<Mutex<HashMap<usize, Layout>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static TASKS: AtomicU32 = AtomicU32::new(0);
static LOCKS: AtomicU32 = AtomicU32::new(0);
#[cfg(not(nv_rs_thread_fixture_with_device))]
static MODULES: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct Identity {
    pid: u64,
    cpu: u32,
    context: u32,
    process_flags: u32,
}

struct Task {
    owner: ThreadId,
    pid: u64,
}

#[repr(C)]
struct Snapshot {
    pid: u64,
    cpu: u32,
    interrupt: u32,
}

struct HeldLock {
    address: usize,
    _guard: MutexGuard<'static, ()>,
}

thread_local! {
    static IDENTITY: Cell<Identity> = const { Cell::new(Identity { pid: 0x9876, cpu: 2, context: 0, process_flags: 0 }) };
    static ALLOCATION_FAIL: Cell<bool> = const { Cell::new(false) };
    static MODULE_FAIL: Cell<bool> = const { Cell::new(false) };
    static HELD: RefCell<Option<HeldLock>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_context(pid: u64, cpu: u32, context: u32, process_flags: u32) {
    IDENTITY.set(Identity {
        pid,
        cpu,
        context,
        process_flags,
    });
}

#[cfg(not(nv_rs_thread_fixture_with_device))]
#[unsafe(no_mangle)]
extern "C" fn fixture_fail(allocation: bool, module: bool) {
    ALLOCATION_FAIL.set(allocation);
    MODULE_FAIL.set(module);
}

#[cfg(not(nv_rs_thread_fixture_with_device))]
#[unsafe(no_mangle)]
extern "C" fn fixture_outstanding() -> u64 {
    STORAGE.lock().unwrap().len() as u64
        | (u64::from(TASKS.load(Ordering::SeqCst)) << 16)
        | (u64::from(MODULES.load(Ordering::SeqCst)) << 32)
        | (u64::from(LOCKS.load(Ordering::SeqCst)) << 48)
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_thread_storage_alloc(bytes: usize) -> *mut c_void {
    if ALLOCATION_FAIL.replace(false) {
        return ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(bytes.max(1), 16) else {
        return ptr::null_mut();
    };
    let storage = unsafe { alloc_zeroed(layout) };
    if !storage.is_null() {
        assert!(STORAGE
            .lock()
            .unwrap()
            .insert(storage.addr(), layout)
            .is_none());
    }
    storage.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_storage_free(storage: *mut c_void) {
    let layout = STORAGE.lock().unwrap().remove(&storage.addr()).unwrap();
    unsafe { dealloc(storage.cast(), layout) };
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_thread_lock_create() -> *mut c_void {
    let lock = unsafe { alloc(Layout::new::<Mutex<()>>()) }.cast::<Mutex<()>>();
    if !lock.is_null() {
        unsafe { lock.write(Mutex::new(())) };
        LOCKS.fetch_add(1, Ordering::SeqCst);
    }
    lock.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_lock_destroy(lock: *mut c_void) {
    // The caller owns the only reference and all guards have been released.
    unsafe { drop(Box::from_raw(lock.cast::<Mutex<()>>())) };
    LOCKS.fetch_sub(1, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_lock(lock: *mut c_void) -> usize {
    assert!(HELD.with(|slot| slot.borrow().is_none()));
    // The caller keeps the allocated lock live until its matching unlock.
    let mutex: &'static Mutex<()> = unsafe { &*lock.cast() };
    let guard = mutex.lock().unwrap();
    HELD.with(|slot| {
        *slot.borrow_mut() = Some(HeldLock {
            address: lock.addr(),
            _guard: guard,
        })
    });
    0x1234
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_thread_unlock(lock: *mut c_void, flags: usize) {
    assert_eq!(flags, 0x1234);
    let held = HELD.with(|slot| slot.borrow_mut().take()).unwrap();
    assert_eq!(held.address, lock.addr());
    drop(held);
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_thread_process_context() -> bool {
    IDENTITY.get().context == 0 && HELD.with(|slot| slot.borrow().is_none())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_task_get(flags: *mut u32) -> *mut c_void {
    if !nv_rs_thread_process_context() {
        return ptr::null_mut();
    }
    let Identity {
        pid, process_flags, ..
    } = IDENTITY.get();
    let task = Box::new(Task {
        owner: thread::current().id(),
        pid,
    });
    unsafe { flags.write(process_flags) };
    TASKS.fetch_add(1, Ordering::SeqCst);
    Box::into_raw(task).cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_task_current(task: *mut c_void) -> bool {
    let task = unsafe { &*task.cast::<Task>() };
    let pid = IDENTITY.get().pid;
    task.pid == pid && task.owner == thread::current().id()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_task_put(task: *mut c_void) {
    unsafe { drop(Box::from_raw(task.cast::<Task>())) };
    TASKS.fetch_sub(1, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_thread_current(out: *mut Snapshot) -> i32 {
    let id = IDENTITY.get();
    let interrupt = id.context & 2 != 0;
    let snapshot = Snapshot {
        pid: if interrupt { 0 } else { id.pid },
        cpu: id.cpu,
        interrupt: u32::from(interrupt),
    };
    unsafe { out.write(snapshot) };
    0
}

#[cfg(not(nv_rs_thread_fixture_with_device))]
#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_module_get() -> bool {
    if MODULE_FAIL.get() {
        return false;
    }
    MODULES.fetch_add(1, Ordering::SeqCst);
    true
}

#[cfg(not(nv_rs_thread_fixture_with_device))]
#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_module_put() {
    MODULES.fetch_sub(1, Ordering::SeqCst);
}

#[cfg(not(nv_rs_thread_fixture_with_device))]
#[unsafe(no_mangle)]
extern "C" fn nv_rs_is_runtime_kthread() -> bool {
    false
}
