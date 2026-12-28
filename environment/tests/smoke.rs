//! Starter smoke tests: the public API works on the serial implementation.
//! Candidate work is expected to add concurrency and contract tests here.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{RawWaker, RawWakerVTable, Waker};

use cue_waker::Registry;

fn counting_waker(counter: Arc<AtomicUsize>) -> Waker {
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

#[test]
fn wake_one_wakes_exactly_one_waiter() {
    let registry = Registry::new();
    let a = Arc::new(AtomicUsize::new(0));
    let b = Arc::new(AtomicUsize::new(0));
    registry.register(7, counting_waker(a.clone()));
    registry.register(7, counting_waker(b.clone()));
    assert!(registry.wake_one(7));
    assert!(registry.wake_one(7));
    assert!(!registry.wake_one(7));
    assert_eq!(a.load(Ordering::SeqCst) + b.load(Ordering::SeqCst), 2);
}

#[test]
fn cancel_revokes_a_live_ticket() {
    let registry = Registry::new();
    let counter = Arc::new(AtomicUsize::new(0));
    let ticket = registry.register(9, counting_waker(counter.clone()));
    assert!(registry.cancel(ticket));
    assert!(!registry.cancel(ticket));
    assert!(!registry.wake_one(9));
    assert_eq!(counter.load(Ordering::SeqCst), 0);
}
