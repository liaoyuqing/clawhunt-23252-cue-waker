//! Group 1: registration and wake_one correspond one to one.

mod zz_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use cue_waker::Registry;
use zz_support::{blocking, counting_waker};

#[test]
fn wake_one_matches_registrations_one_to_one() {
    let registry = Registry::new();
    assert!(!registry.wake_one(5), "empty registry reported a wake");

    let mut counters = Vec::new();
    for _ in 0..8 {
        let counter = Arc::new(AtomicUsize::new(0));
        registry.register(31, counting_waker(Arc::clone(&counter)));
        counters.push(counter);
    }
    let mut woken = 0usize;
    for call in 0..8 {
        let before = woken;
        let result = registry.wake_one(31);
        woken = counters.iter().map(|c| c.load(Ordering::SeqCst)).sum();
        if woken != before + 1 {
            blocking(
                "wake_mismatch",
                &format!("wake_one call {call} returned {result} and woken went from {before} to {woken}"),
            );
        }
        if counters.iter().any(|c| c.load(Ordering::SeqCst) > 1) {
            blocking("double_wake", "a waiter was woken more than once");
        }
    }
    assert!(!registry.wake_one(31), "more wakes than registrations");

    // Interleaved keys: waking one key must not touch another key's waiter.
    let a = Arc::new(AtomicUsize::new(0));
    let b = Arc::new(AtomicUsize::new(0));
    registry.register(10, counting_waker(Arc::clone(&a)));
    registry.register(20, counting_waker(Arc::clone(&b)));
    assert!(registry.wake_one(20));
    if b.load(Ordering::SeqCst) != 1 || a.load(Ordering::SeqCst) != 0 {
        blocking("key_leak", "wake_one touched the wrong key");
    }
    assert!(registry.wake_one(10));
    assert_eq!(a.load(Ordering::SeqCst), 1);

    // A cancelled waiter never contributes a wake and never blocks later ones.
    let first = Arc::new(AtomicUsize::new(0));
    let second = Arc::new(AtomicUsize::new(0));
    let t1 = registry.register(41, counting_waker(Arc::clone(&first)));
    registry.register(41, counting_waker(Arc::clone(&second)));
    assert!(registry.cancel(t1));
    assert!(!registry.cancel(t1));
    assert_eq!(first.load(Ordering::SeqCst), 0, "cancel must not wake");
    if !registry.wake_one(41) {
        blocking("lost_wake", "wake_one skipped a live waiter behind a cancelled one");
    }
    assert_eq!(second.load(Ordering::SeqCst), 1);
    assert_eq!(first.load(Ordering::SeqCst), 0);
    assert!(!registry.wake_one(41), "cancelled waiter must not be woken");
    assert!(!registry.cancel(t1));
}
