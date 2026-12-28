//! Group 5: multi-key isolation plus a million-round stress run that neither
//! loses nor duplicates a wake.

mod zz_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use cue_waker::Registry;
use zz_support::{blocking, counting_waker};

#[test]
fn multi_key_isolation_and_million_round_stress() {
    // A wake for one key never touches a waiter registered on another key.
    let registry = Registry::new();
    let idle = Arc::new(AtomicUsize::new(0));
    let idle_ticket = registry.register(2, counting_waker(Arc::clone(&idle)));
    assert!(!registry.wake_one(1));
    if idle.load(Ordering::SeqCst) != 0 {
        blocking("key_leak", "wake_one for key 1 woke a waiter on key 2");
    }
    assert!(registry.cancel(idle_ticket));

    const THREADS: usize = 8;
    const ROUNDS: usize = 125_000;
    let registry = Arc::new(Registry::new());
    let started = Instant::now();
    let mut handles = Vec::new();
    for thread_id in 0..THREADS {
        let reg = Arc::clone(&registry);
        handles.push(thread::spawn(move || {
            let key = 0x1000_0000u64 + thread_id as u64;
            let counter = Arc::new(AtomicUsize::new(0));
            let waker = counting_waker(Arc::clone(&counter));
            let mut wakes = 0usize;
            for _ in 0..ROUNDS {
                let ticket = reg.register(key, waker.clone());
                if reg.wake_one(key) {
                    wakes += 1;
                }
                std::hint::black_box(ticket);
            }
            (wakes, counter.load(Ordering::SeqCst))
        }));
    }
    let mut total_wakes = 0usize;
    let mut total_woken = 0usize;
    for handle in handles {
        let (wakes, woken) = handle.join().expect("stress worker panicked");
        total_wakes += wakes;
        total_woken += woken;
    }
    let elapsed = started.elapsed();
    if total_woken > THREADS * ROUNDS {
        blocking(
            "double_wake",
            &format!("{} distinct waits were registered but {total_woken} wakes happened", THREADS * ROUNDS),
        );
    }
    if total_wakes != THREADS * ROUNDS || total_woken != THREADS * ROUNDS {
        blocking(
            "count_corruption",
            &format!("wakes={total_wakes} woken={total_woken} expected={}", THREADS * ROUNDS),
        );
    }
    assert!(
        elapsed < Duration::from_secs(100),
        "million-round stress took {elapsed:?}"
    );

    // Shared keys: eight threads, four keys, one global wake counter.
    const SHARED_ROUNDS: usize = 62_500;
    let registry = Arc::new(Registry::new());
    let woken = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for thread_id in 0..8u64 {
        let reg = Arc::clone(&registry);
        let woken = Arc::clone(&woken);
        handles.push(thread::spawn(move || {
            let key = 0x2000_0000u64 + (thread_id % 4);
            let waker = counting_waker(Arc::clone(&woken));
            for _ in 0..SHARED_ROUNDS {
                let ticket = reg.register(key, waker.clone());
                let _ = reg.wake_one(key);
                std::hint::black_box(ticket);
            }
        }));
    }
    for handle in handles {
        handle.join().expect("shared-key worker panicked");
    }
    loop {
        let mut drained = false;
        for offset in 0..4u64 {
            if registry.wake_one(0x2000_0000u64 + offset) {
                drained = true;
            }
        }
        if !drained {
            break;
        }
    }
    let expected = 8 * SHARED_ROUNDS;
    let got = woken.load(Ordering::SeqCst);
    if got > expected {
        blocking("double_wake", &format!("{got} wakes for {expected} shared-key registrations"));
    }
    if got != expected {
        blocking(
            "count_corruption",
            &format!("shared-key wakes={got} expected={expected}"),
        );
    }
}
