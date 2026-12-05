// SPDX-License-Identifier: MIT

//! Failure and worker-lifetime tests for the diagnostic file cleanup policy.

#[path = "../../kernel-open/nvidia/file_cleanup.rs"]
mod file_cleanup;

use file_cleanup::{Attempt, Cleanup};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Default)]
struct Trace {
    attempts: u32,
    destroyed: u32,
    pins: u32,
    puts: u32,
    pause_put: bool,
    release_put: bool,
    destroy_entered: bool,
    destroy_finished: bool,
}

struct Context {
    state: Box<[u8; 64]>,
    failures: u32,
}

impl Context {
    fn new(failures: u32) -> Box<Self> {
        Box::new(Self {
            state: Box::new([0x5a; 64]),
            failures,
        })
    }
}

#[derive(Default)]
struct State {
    trace: Trace,
    ready: VecDeque<Box<Context>>,
    permits: u32,
    stopping: bool,
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

impl Queue {
    fn start(fail_allocation: bool) -> Result<(Arc<Self>, JoinHandle<()>), i32> {
        if fail_allocation {
            return Err(-12);
        }
        let queue = Arc::new(Self::default());
        let worker = Arc::clone(&queue);
        Ok((queue, thread::spawn(move || worker.work())))
    }

    fn work(&self) {
        loop {
            let mut state = self
                .changed
                .wait_while(self.state.lock().unwrap(), |state| {
                    (state.ready.is_empty() || state.permits == 0)
                        && !(state.stopping && state.ready.is_empty())
                })
                .unwrap();
            if state.stopping && state.ready.is_empty() {
                return;
            }
            let file = state.ready.pop_front().unwrap();
            state.permits -= 1;
            drop(state);
            file_cleanup::close(self, file, Attempt::Retry);
        }
    }

    fn wait(&self, condition: impl Fn(&Trace) -> bool) -> std::sync::MutexGuard<'_, State> {
        let (state, _) = self
            .changed
            .wait_timeout_while(
                self.state.lock().unwrap(),
                Duration::from_secs(5),
                |state| !condition(&state.trace),
            )
            .unwrap();
        assert!(
            condition(&state.trace),
            "cleanup worker did not make progress"
        );
        state
    }

    fn permit(&self) {
        self.state.lock().unwrap().permits += 1;
        self.changed.notify_all();
    }

    fn stop(&self, worker: JoinHandle<()>) {
        let mut state = self.state.lock().unwrap();
        state.trace.destroy_entered = true;
        state.stopping = true;
        self.changed.notify_all();
        drop(state);
        worker.join().unwrap();
        let mut state = self.state.lock().unwrap();
        assert!(state.ready.is_empty());
        state.trace.destroy_finished = true;
        self.changed.notify_all();
    }
}

impl Cleanup for Queue {
    type File = Box<Context>;

    fn close(&self, file: &mut Self::File) -> i32 {
        assert_eq!(file.state[0], 0x5a);
        self.state.lock().unwrap().trace.attempts += 1;
        self.changed.notify_all();
        if file.failures == 0 {
            0
        } else {
            file.failures -= 1;
            -16
        }
    }

    fn destroy(&self, file: Self::File) {
        assert_eq!(file.state[0], 0x5a);
        drop(file);
        self.state.lock().unwrap().trace.destroyed += 1;
        self.changed.notify_all();
    }

    fn pin(&self) {
        self.state.lock().unwrap().trace.pins += 1;
        self.changed.notify_all();
    }

    fn unpin(&self) {
        let mut state = self.state.lock().unwrap();
        assert_eq!(state.trace.pins, 1);
        state.trace.pins -= 1;
        state.trace.puts += 1;
        self.changed.notify_all();
        let _state = self
            .changed
            .wait_while(state, |state| {
                state.trace.pause_put && !state.trace.release_put
            })
            .unwrap();
    }

    fn requeue(&self, file: Self::File, _: Attempt, error: i32) {
        let mut state = self.state.lock().unwrap();
        assert_eq!(error, -16);
        assert_eq!(state.trace.pins, 1);
        assert!(!state.stopping);
        state.ready.push_back(file);
        self.changed.notify_all();
    }
}

#[test]
fn synchronous_close_uses_the_vfs_reference_and_never_queues_work() {
    assert!(matches!(Queue::start(true), Err(-12)));
    let (queue, worker) = Queue::start(false).unwrap();
    let mut private = Some(Context::new(0));
    let file = private.take().unwrap();
    assert!(private.is_none());
    assert_eq!(file_cleanup::close(&*queue, file, Attempt::Release), 0);
    queue.stop(worker);
    let state = queue.state.lock().unwrap();
    let trace = &state.trace;
    assert!(trace.destroy_finished);
    assert_eq!(
        (trace.attempts, trace.destroyed, trace.pins, trace.puts),
        (1, 1, 0, 0)
    );
}

#[test]
fn failed_close_retains_one_pin_and_shutdown_joins_the_finishing_worker() {
    let (queue, worker) = Queue::start(false).unwrap();
    let mut private = Some(Context::new(2));
    let file = private.take().unwrap();
    assert!(private.is_none());
    assert_eq!(file_cleanup::close(&*queue, file, Attempt::Release), -16);
    {
        let state = queue.state.lock().unwrap();
        let trace = &state.trace;
        assert_eq!((trace.attempts, trace.destroyed, trace.pins), (1, 0, 1));
        assert_eq!(state.ready.len(), 1);
    }
    queue.permit();
    {
        let mut state = queue.wait(|trace| trace.attempts == 2);
        assert_eq!((state.trace.pins, state.trace.destroyed), (1, 0));
        state.trace.pause_put = true;
    }
    queue.permit();
    {
        let state = queue.wait(|trace| trace.puts == 1);
        assert_eq!(
            (
                state.trace.attempts,
                state.trace.destroyed,
                state.trace.pins
            ),
            (3, 1, 0)
        );
    }

    let shutdown = Arc::clone(&queue);
    let exit = thread::spawn(move || shutdown.stop(worker));
    {
        let mut state = queue.wait(|trace| trace.destroy_entered);
        assert!(!state.trace.destroy_finished);
        state.trace.release_put = true;
        queue.changed.notify_all();
    }
    exit.join().unwrap();
    let state = queue.state.lock().unwrap();
    assert!(state.trace.destroy_finished);
    assert_eq!(
        (state.trace.pins, state.trace.puts, state.trace.destroyed),
        (0, 1, 1)
    );
}
