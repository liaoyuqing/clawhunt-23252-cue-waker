//! Group 3: a stale ticket never affects a slot reused by a later
//! registration, on the same or on another key, and never hits a reused slot.

mod zz_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use cue_waker::Registry;
use zz_support::{blocking, counting_waker};

#[test]
fn stale_tickets_never_affect_reused_slots() {
    let registry = Registry::new();
    let key = 77u64;
    let mut stale = Vec::new();
    // Free 128 slots: half by cancel, half by wake, so the pool recycles.
    for round in 0..128u64 {
        let counter = Arc::new(AtomicUsize::new(0));
        let ticket = registry.register(key, counting_waker(counter));
        if round % 2 == 0 {
            assert!(registry.cancel(ticket));
        } else {
            assert!(registry.wake_one(key));
        }
        stale.push(ticket);
    }

    for round in 0..512usize {
        let counter = Arc::new(AtomicUsize::new(0));
        let live = registry.register(key, counting_waker(Arc::clone(&counter)));
        for offset in [0usize, 1, 37, 127] {
            let old = stale[(round + offset) % stale.len()];
            if registry.cancel(old) {
                blocking(
                    "stale_hit",
                    &format!("round {round}: stale ticket cancelled a live waiter"),
                );
            }
            if counter.load(Ordering::SeqCst) != 0 {
                blocking("stale_hit", "a stale ticket woke a waiter");
            }
        }
        if !registry.wake_one(key) {
            blocking("lost_wake", &format!("round {round}: live waiter could not be woken"));
        }
        if counter.load(Ordering::SeqCst) != 1 {
            blocking("count_corruption", "live waiter woken the wrong number of times");
        }
        assert!(!registry.cancel(live), "a woken ticket is no longer live");
        for offset in [0usize, 1, 37, 127] {
            let old = stale[(round + offset) % stale.len()];
            assert!(!registry.cancel(old));
        }
    }
}

#[test]
fn stale_tickets_never_affect_other_keys() {
    let registry = Registry::new();
    let mut stale = Vec::new();
    for round in 0..64u64 {
        let counter = Arc::new(AtomicUsize::new(0));
        let ticket = registry.register(round, counting_waker(counter));
        assert!(registry.cancel(ticket));
        stale.push(ticket);
    }
    for round in 0..256usize {
        let key = (round as u64) % 64;
        let counter = Arc::new(AtomicUsize::new(0));
        let live = registry.register(key, counting_waker(Arc::clone(&counter)));
        for offset in 0..8usize {
            let old = stale[(round + offset * 7) % stale.len()];
            if registry.cancel(old) {
                blocking("stale_hit", "stale ticket from another key cancelled a live waiter");
            }
        }
        if counter.load(Ordering::SeqCst) != 0 {
            blocking("stale_hit", "a stale ticket woke a waiter");
        }
        assert!(registry.wake_one(key));
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert!(!registry.cancel(live));
    }
}
