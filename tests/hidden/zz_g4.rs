//! Group 4: a waker that re-enters register, cancel and wake_one must not
//! deadlock or panic.

mod zz_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use cue_waker::Registry;
use zz_support::{blocking, counting_waker, reentrant_waker, Reentrant};

fn run_reentrant(outer_key: u64, reenter_key: u64) {
    let ctx = Arc::new(Reentrant {
        registry: Registry::new(),
        key: reenter_key,
        calls: AtomicUsize::new(0),
        inner_wakes: Arc::new(AtomicUsize::new(0)),
        reenter: true,
    });
    let outer = ctx
        .registry
        .register(outer_key, reentrant_waker(Arc::clone(&ctx)));
    let (tx, rx) = mpsc::channel();
    let worker = Arc::clone(&ctx);
    thread::spawn(move || {
        let woke = worker.registry.wake_one(outer_key);
        let _ = tx.send(woke);
    });
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(true) => {}
        Ok(false) => blocking("reentry_lost", "outer waiter was not woken"),
        Err(RecvTimeoutError::Timeout) => {
            blocking("reentry_hang", "waker re-entry deadlocked register, cancel or wake_one")
        }
        Err(RecvTimeoutError::Disconnected) => {
            blocking("reentry_panic", "waker re-entry panicked")
        }
    }
    if ctx.calls.load(Ordering::SeqCst) != 1 {
        blocking("reentry_count", "reentrant waker ran the wrong number of times");
    }
    if ctx.inner_wakes.load(Ordering::SeqCst) != 1 {
        blocking("reentry_lost", "reentrant wake_one did not wake its waiter");
    }
    assert!(!ctx.registry.cancel(outer));

    // The registry stays fully usable afterwards.
    let probe = Arc::new(AtomicUsize::new(0));
    let ticket = ctx
        .registry
        .register(outer_key, counting_waker(Arc::clone(&probe)));
    assert!(ctx.registry.wake_one(outer_key));
    assert_eq!(probe.load(Ordering::SeqCst), 1);
    assert!(!ctx.registry.cancel(ticket));
    assert!(!ctx.registry.wake_one(outer_key));
}

#[test]
fn reentrant_waker_on_same_key_does_not_deadlock() {
    run_reentrant(42, 42);
}

#[test]
fn reentrant_waker_on_other_key_does_not_deadlock() {
    run_reentrant(42, 0x5555);
}
