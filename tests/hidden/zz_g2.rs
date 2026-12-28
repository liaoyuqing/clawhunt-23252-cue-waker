//! Group 2: cancel and wake_one racing on the same ticket have exactly one
//! winner, and concurrent wake_one calls never double-wake a waiter.

mod zz_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;

use cue_waker::Registry;
use zz_support::{blocking, counting_waker};

#[test]
fn cancel_and_wake_one_race_has_one_winner() {
    let registry = Arc::new(Registry::new());
    for round in 0..300u64 {
        let key = 100 + (round % 8);
        let counter = Arc::new(AtomicUsize::new(0));
        let ticket = registry.register(key, counting_waker(Arc::clone(&counter)));
        let barrier = Arc::new(Barrier::new(8));
        let mut handles = Vec::new();
        for racer in 0..8 {
            let reg = Arc::clone(&registry);
            let bar = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                bar.wait();
                if racer < 4 {
                    reg.cancel(ticket)
                } else {
                    reg.wake_one(key)
                }
            }));
        }
        let results: Vec<bool> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let cancel_won = results[..4].iter().any(|&won| won);
        let wake_won = results[4..].iter().any(|&won| won);
        let winners = results.iter().filter(|&&won| won).count();
        let wakes = counter.load(Ordering::SeqCst);
        if cancel_won && wake_won {
            blocking("cancel_wake_both_true", "cancel and wake_one both returned true");
        }
        if winners != 1 {
            blocking(
                "race_winner_count",
                &format!("round {round}: expected exactly one winner, got {results:?}"),
            );
        }
        if wakes > 1 {
            blocking("double_wake", &format!("round {round}: waiter woken {wakes} times"));
        }
        if wake_won && wakes != 1 {
            blocking("wake_true_without_call", "wake_one returned true without calling the waker");
        }
        if cancel_won && wakes != 0 {
            blocking("cancelled_waiter_woken", "a cancelled waiter was woken");
        }
    }
}

#[test]
fn concurrent_wake_one_storm_never_double_wakes() {
    const WAITERS: usize = 8_192;
    const WAKERS: usize = 8;
    let registry = Arc::new(Registry::new());
    let key = 0xAB00u64;
    let mut counters = Vec::new();
    for _ in 0..WAITERS {
        let counter = Arc::new(AtomicUsize::new(0));
        registry.register(key, counting_waker(Arc::clone(&counter)));
        counters.push(counter);
    }
    let mut handles = Vec::new();
    for _ in 0..WAKERS {
        let reg = Arc::clone(&registry);
        handles.push(thread::spawn(move || {
            let mut claimed = 0usize;
            for _ in 0..WAITERS {
                if reg.wake_one(key) {
                    claimed += 1;
                }
            }
            claimed
        }));
    }
    let claimed: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
    let woken: usize = counters.iter().map(|c| c.load(Ordering::SeqCst)).sum();
    let twice = counters.iter().filter(|c| c.load(Ordering::SeqCst) > 1).count();
    if twice > 0 {
        blocking("double_wake", &format!("{twice} waiters were woken more than once"));
    }
    if claimed != WAITERS || woken != WAITERS {
        blocking(
            "count_corruption",
            &format!("claimed={claimed} woken={woken} waiters={WAITERS}"),
        );
    }
}
