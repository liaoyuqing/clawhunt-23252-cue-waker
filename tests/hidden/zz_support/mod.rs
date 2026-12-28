//! Shared helpers for the hidden contract tests. Only the public API of the
//! crate is used: hand-built wakers plus register / wake_one / cancel.
#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{RawWaker, RawWakerVTable, Waker};

use cue_waker::Registry;

/// Prints a machine-readable blocking marker and fails the test.
pub fn blocking(code: &str, detail: &str) -> ! {
    eprintln!("BLOCKING:{code} {detail}");
    panic!("{detail}");
}

pub fn counting_waker(counter: Arc<AtomicUsize>) -> Waker {
    unsafe fn clone(ptr: *const ()) -> RawWaker {
        let arc = Arc::from_raw(ptr as *const AtomicUsize);
        let cloned = Arc::clone(&arc);
        std::mem::forget(arc);
        RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)
    }
    unsafe fn wake(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const AtomicUsize);
        arc.fetch_add(1, Ordering::SeqCst);
    }
    unsafe fn wake_by_ref(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const AtomicUsize);
        arc.fetch_add(1, Ordering::SeqCst);
        std::mem::forget(arc);
    }
    unsafe fn drop_waker(ptr: *const ()) {
        drop(Arc::from_raw(ptr as *const AtomicUsize));
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop_waker);
    let data = Arc::into_raw(counter) as *const ();
    unsafe { Waker::from_raw(RawWaker::new(data, &VTABLE)) }
}

/// A waker that, when woken, re-enters the registry: it registers a waiter,
/// cancels a ticket, registers another waiter and calls wake_one, all on the
/// same key while the outer wake_one call is still on the stack.
pub struct Reentrant {
    pub registry: Registry,
    pub key: u64,
    pub calls: AtomicUsize,
    pub inner_wakes: Arc<AtomicUsize>,
    pub reenter: bool,
}

pub fn reentrant_waker(ctx: Arc<Reentrant>) -> Waker {
    unsafe fn clone(ptr: *const ()) -> RawWaker {
        let arc = Arc::from_raw(ptr as *const Reentrant);
        let cloned = Arc::clone(&arc);
        std::mem::forget(arc);
        RawWaker::new(Arc::into_raw(cloned) as *const (), &REENTRANT_VTABLE)
    }
    unsafe fn wake(ptr: *const ()) {
        let ctx = Arc::from_raw(ptr as *const Reentrant);
        ctx.calls.fetch_add(1, Ordering::SeqCst);
        if ctx.reenter {
            let ticket = ctx
                .registry
                .register(ctx.key, counting_waker(Arc::clone(&ctx.inner_wakes)));
            let cancelled = ctx.registry.cancel(ticket);
            assert!(cancelled, "reentrant cancel of a fresh ticket failed");
            let _inner = ctx
                .registry
                .register(ctx.key, counting_waker(Arc::clone(&ctx.inner_wakes)));
            assert!(
                ctx.registry.wake_one(ctx.key),
                "reentrant wake_one failed to wake the fresh waiter"
            );
        }
    }
    unsafe fn wake_by_ref(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const Reentrant);
        arc.calls.fetch_add(1, Ordering::SeqCst);
        std::mem::forget(arc);
    }
    unsafe fn drop_waker(ptr: *const ()) {
        drop(Arc::from_raw(ptr as *const Reentrant));
    }
    static REENTRANT_VTABLE: RawWakerVTable =
        RawWakerVTable::new(clone, wake, wake_by_ref, drop_waker);
    let data = Arc::into_raw(ctx) as *const ();
    unsafe { Waker::from_raw(RawWaker::new(data, &REENTRANT_VTABLE)) }
}
