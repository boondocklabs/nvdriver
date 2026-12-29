# SPDX-License-Identifier: MIT
"""Run the Rust BAR1 lifecycle against a single simulated PCI function."""
from native_fixture import KERNEL, function, run_rust_case


def run_bar1_case(case, main):
    lifecycle = (KERNEL / "nvidia/rmapi_bar1_lifecycle.rs").read_text()
    dynamic = (KERNEL / "nvidia/rmapi_bar1_dynamic.rs").read_text()
    types = lifecycle[lifecycle.index("#[derive(Clone, Copy, PartialEq)]"):
                      lifecycle.index("fn with_node<T>")]
    functions = ("notify", "pm_bar1_gen", "runtime_bar1_seq", "quiesce", "block",
                 "runtime_userd_ready_pm_gen", "restore", "quiesce_for_retirement", "commit_runtime_bar1",
                 "restore_runtime", "restore_runtime_bar1_seq", "rollback_runtime_bar1_seq",
                 "execute", "submit", "commit_pm_bar1_suspend_bounded")
    code = "\n".join(function(lifecycle, name) for name in functions)
    run_rust_case(MOCK + types.replace("pub(super) ", "") + code + function(dynamic, "static_limit") + main, case)


MOCK = r"""
#![allow(non_camel_case_types,non_upper_case_globals,dead_code,unused_unsafe)]
use std::{cell::{Cell,RefCell},ptr,sync::atomic::{AtomicBool,Ordering}};
const BUSY:i32 = -16;
const GPU:u32 = 0x101;
const MAX_GPUS:usize = 1;
const LIMIT:u64 = 1 << 26;
type Callback = fn(u32,u32,Option<usize>)->Result<(),i32>;

#[derive(Default)]
struct GpuNode {
    live:bool, pdev:*mut b::pci_dev, gpu_id:u32, bar1:Lifecycle,
    dyn_bar1_lost:bool, userd_pm_lost:bool, dyn_bar1_live:bool,
    userd_runtime_live:bool, pascal_userd_gpu:bool, static_bar1_end: Option<u64>,
}

#[derive(Default)]
struct State {
    tick:usize, sleeps:u32, bump:bool, puts:u32, revokes:u32,
    calls:u32, busy:u32, contention:u32, native:u32, refuse:u32, rollback:u32, held:bool, quiesce_busy:bool,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static NODE: RefCell<GpuNode> = RefCell::new(GpuNode::default());
    static CALLBACK: Cell<Option<Callback>> = const { Cell::new(None) };
}
fn state<T>(f:impl FnOnce(&mut State)->T)->T { STATE.with_borrow_mut(f) }
fn reset(seq:u64) {
    state(|s| *s=State::default());
    let mut bar1 = Lifecycle::new(1);
    bar1.runtime = seq;
    bar1.dma = 42;
    NODE.with_borrow_mut(|n| *n=GpuNode{
        live:true, pdev:ptr::dangling_mut(), gpu_id:GPU, bar1,
        static_bar1_end:Some(LIMIT),dyn_bar1_live:true,
        userd_runtime_live:true,pascal_userd_gpu:true,..GpuNode::default()
    });
}
static LOCKED:AtomicBool=AtomicBool::new(false);
struct DeviceLock;
impl DeviceLock {
    fn lock()->Self {assert!(!LOCKED.swap(true,Ordering::SeqCst)); Self}
}
impl Drop for DeviceLock {fn drop(&mut self) {assert!(LOCKED.swap(false,Ordering::SeqCst));}}
fn gpu_node(i:usize)->*mut GpuNode {
    assert_eq!(i,0);
    assert!(LOCKED.load(Ordering::SeqCst));
    NODE.with(|n|n.as_ptr())
}
fn with_node<T>(gpu:u32,f:impl FnOnce(&mut GpuNode)->T)->Option<T> {
    let _guard=DeviceLock::lock();
    (gpu==GPU).then(|| NODE.with_borrow_mut(f))
}
struct Pci(*mut b::pci_dev);
impl Drop for Pci {fn drop(&mut self) {state(|s|s.puts+=1)}}
fn pci_device(gpu:u32)->Option<Pci> {with_node(gpu,|n|Pci(n.pdev))}
struct Callbacks;
static MODESET:Callbacks=Callbacks;
static IN_CALLBACK:AtomicBool=AtomicBool::new(false);
struct Guard(Option<Callback>);
impl std::ops::Deref for Guard {type Target=Option<Callback>;fn deref(&self)->&Self::Target {&self.0}}
impl Drop for Guard {fn drop(&mut self) {assert!(IN_CALLBACK.swap(false,Ordering::SeqCst));}}
impl Callbacks {
    fn lock(&self)->Guard {
        assert!(!LOCKED.load(Ordering::SeqCst));
        assert!(!IN_CALLBACK.swap(true,Ordering::SeqCst));
        Guard(CALLBACK.get())
    }
    fn try_lock(&self)->Option<Guard> {
        if state(|s|s.contention>s.sleeps) {None} else {Some(self.lock())}
    }
}
fn now()->usize {state(|s|s.tick)}
fn until(ms:u32)->usize {now()+ms as usize}
fn expired(d:usize)->bool {d<=now()}
fn work(i:usize)->usize {i}
mod b {
    use super::*;
    pub type pci_dev=u8;
    pub const wq_misc_consts_WORK_CPU_UNBOUND:i32=0;
    pub const system_dfl_wq:usize=0;
    pub fn queue_work_on(_:i32,_:usize,_:usize){}
    pub fn msleep(ms:u32) {
        assert_eq!(ms,1);
        assert!(!LOCKED.load(Ordering::SeqCst));
        assert!(!IN_CALLBACK.load(Ordering::SeqCst));
        if let Some(req)=with_node(GPU,|n|n.bar1.pending.take()).unwrap() {
            let status=execute(GPU,req);
            with_node(GPU,|n|{n.bar1.status=status;n.bar1.done=req.ticket;});
        }
        if state(|s|{s.tick+=1;s.sleeps+=1;assert!(s.sleeps<200);s.bump}) {
            with_node(GPU,|n|n.bar1.runtime+=1);
        }
    }
}
mod vram {
    use super::*;
    pub fn block_pdev_runtime(_:*mut u8)->(u64,bool) {
        assert!(LOCKED.load(Ordering::SeqCst));
        (42,state(|s|s.held))
    }
    pub fn quiesce_pdev_bounded(_:*mut u8,d:usize,permanent:bool)->Result<(),i32> {
        assert!(!LOCKED.load(Ordering::SeqCst));
        assert!(d>now() && !permanent);
        if state(|s|s.quiesce_busy) {Err(BUSY)} else {Ok(())}
    }
    pub fn mark_runtime_committed(_:*mut u8,g:u64){assert_eq!(g,42)}
    pub fn restore_runtime_bounded(_:*mut u8,d:usize,g:u64)->bool {
        assert!(!LOCKED.load(Ordering::SeqCst));
        assert!(!IN_CALLBACK.load(Ordering::SeqCst));
        assert_eq!(g,42);assert!(d>now());
        state(|s|{s.native+=1;s.native>s.refuse})
    }
    pub fn rollback_runtime_bounded(p:*mut u8,d:usize,g:u64)->bool {
        state(|s|s.rollback+=1);
        restore_runtime_bounded(p,d,g)
    }
}
mod rmapi_userd {pub fn nv_rs_rmapi_revoke_runtime_userd(_:u32,_:bool){}}
mod mappings {
    pub fn revoke_runtime(_:u32,_:bool,_:bool){super::state(|s|s.revokes+=1)}
}
"""
