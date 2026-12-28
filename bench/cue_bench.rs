//! Synthetic load generator for the Cue wait registry benchmark.
//!
//! Usage: cue_bench load1 | cue_bench load2
//! Prints exactly one JSON object on stdout. The driver alternates a pristine
//! starter binary and the evaluated binary; this program only executes the two
//! fixed workloads and self-reports elapsed nanoseconds through Instant.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{RawWaker, RawWakerVTable, Waker};
use std::thread;
use std::time::Instant;

use cue_waker::Registry;

fn counter_waker(counter: Arc<AtomicUsize>) -> Waker {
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

fn flag_waker(flag: Arc<AtomicBool>) -> Waker {
    unsafe fn clone(ptr: *const ()) -> RawWaker {
        let arc = Arc::from_raw(ptr as *const AtomicBool);
        let cloned = Arc::clone(&arc);
        std::mem::forget(arc);
        RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)
    }
    unsafe fn wake(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const AtomicBool);
        arc.store(true, Ordering::SeqCst);
    }
    unsafe fn wake_by_ref(ptr: *const ()) {
        let arc = Arc::from_raw(ptr as *const AtomicBool);
        arc.store(true, Ordering::SeqCst);
        std::mem::forget(arc);
    }
    unsafe fn drop_waker(ptr: *const ()) {
        drop(Arc::from_raw(ptr as *const AtomicBool));
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop_waker);
    let data = Arc::into_raw(flag) as *const ();
    unsafe { Waker::from_raw(RawWaker::new(data, &VTABLE)) }
}

fn peak_rss_kib() -> u64 {
    let Ok(text) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            if let Some(number) = rest.split_whitespace().next() {
                return number.parse().unwrap_or(0);
            }
        }
    }
    0
}

fn load1() -> String {
    const THREADS: usize = 8;
    const ROUNDS: usize = 250_000;
    let registry = Arc::new(Registry::new());
    let started = Instant::now();
    let mut handles = Vec::with_capacity(THREADS);
    for thread_id in 0..THREADS {
        let registry = Arc::clone(&registry);
        handles.push(thread::spawn(move || {
            let key = 0x1000_0000u64 + thread_id as u64;
            let counter = Arc::new(AtomicUsize::new(0));
            let waker = counter_waker(Arc::clone(&counter));
            let mut wakes = 0usize;
            for _ in 0..ROUNDS {
                let ticket = registry.register(key, waker.clone());
                if registry.wake_one(key) {
                    wakes += 1;
                }
                std::hint::black_box(ticket);
            }
            let woken = counter.load(Ordering::SeqCst);
            assert_eq!(wakes, ROUNDS, "wake_one failed to claim a waiter");
            assert_eq!(woken, ROUNDS, "waker call count does not match");
            woken
        }));
    }
    let mut total = 0usize;
    for handle in handles {
        total += handle.join().expect("worker panicked");
    }
    let elapsed_ns = started.elapsed().as_nanos() as u64;
    assert_eq!(total, THREADS * ROUNDS, "lost or duplicated wake");
    format!(
        "{{\"load\":\"load1\",\"threads\":{THREADS},\"rounds_per_thread\":{ROUNDS},\"total_rounds\":{},\"total_wakes\":{total},\"elapsed_ns\":{elapsed_ns},\"peak_rss_kib\":{}}}",
        THREADS * ROUNDS,
        peak_rss_kib()
    )
}

fn load2() -> String {
    const WAITERS: usize = 65_536;
    const WAKERS: usize = 16;
    let registry = Arc::new(Registry::new());
    let key = 0x00C0_FFEEu64;
    let flags: Vec<Arc<AtomicBool>> = (0..WAITERS)
        .map(|_| Arc::new(AtomicBool::new(false)))
        .collect();

    let register_started = Instant::now();
    for flag in &flags {
        registry.register(key, flag_waker(Arc::clone(flag)));
    }
    let register_ns = register_started.elapsed().as_nanos() as u64;

    let succeeded = Arc::new(AtomicUsize::new(0));
    let wake_started = Instant::now();
    let mut handles = Vec::with_capacity(WAKERS);
    for _ in 0..WAKERS {
        let registry = Arc::clone(&registry);
        let done = Arc::clone(&succeeded);
        handles.push(thread::spawn(move || {
            while done.load(Ordering::Acquire) < WAITERS {
                if registry.wake_one(key) {
                    done.fetch_add(1, Ordering::AcqRel);
                } else {
                    std::hint::spin_loop();
                }
            }
        }));
    }
    for handle in handles {
        handle.join().expect("waker panicked");
    }
    let wake_ns = wake_started.elapsed().as_nanos() as u64;
    let elapsed_ns = register_started.elapsed().as_nanos() as u64;
    let flagged = flags.iter().filter(|f| f.load(Ordering::SeqCst)).count();
    assert_eq!(flagged, WAITERS, "not every waiter flag was set");
    assert_eq!(succeeded.load(Ordering::SeqCst), WAITERS);
    format!(
        "{{\"load\":\"load2\",\"waiters\":{WAITERS},\"waker_threads\":{WAKERS},\"flagged\":{flagged},\"register_ns\":{register_ns},\"wake_ns\":{wake_ns},\"elapsed_ns\":{elapsed_ns},\"peak_rss_kib\":{}}}",
        peak_rss_kib()
    )
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let out = match mode.as_str() {
        "load1" => load1(),
        "load2" => load2(),
        other => {
            eprintln!("unknown workload: {other}");
            std::process::exit(2);
        }
    };
    println!("{out}");
}
