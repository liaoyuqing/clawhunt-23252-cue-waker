//! Starter registry: one global mutex, a linear-scan free-slot table and one
//! waiting queue per key. Correct, but every operation is serialized.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::Mutex;
use std::task::Waker;

const FREE: u8 = 0;
const WAITING: u8 = 1;

/// Opaque handle to one registration.
#[derive(Clone, Copy)]
pub struct Ticket {
    key: u64,
    index: usize,
    generation: u64,
}

impl Ticket {
    fn new(key: u64, index: usize, generation: u64) -> Self {
        Ticket {
            key,
            index,
            generation,
        }
    }
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ticket { .. }")
    }
}

struct Slot {
    key: u64,
    generation: u64,
    state: u8,
    waker: Option<Waker>,
}

struct Inner {
    slots: Vec<Slot>,
    queues: HashMap<u64, VecDeque<(usize, u64)>>,
}

/// Wait registry shared by every task of the Cue runtime.
pub struct Registry {
    inner: Mutex<Inner>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Registry {
            inner: Mutex::new(Inner {
                slots: Vec::new(),
                queues: HashMap::new(),
            }),
        }
    }

    /// Registers a waiter for `key` and returns its ticket.
    ///
    /// The registration becomes visible before this call returns.
    pub fn register(&self, key: u64, waker: Waker) -> Ticket {
        let mut inner = self.inner.lock().unwrap();
        // Linear scan of the free-slot table: the first free slot wins.
        let mut free_index = None;
        for (i, slot) in inner.slots.iter().enumerate() {
            if slot.state == FREE {
                free_index = Some(i);
                break;
            }
        }
        let index = match free_index {
            Some(i) => {
                let slot = &mut inner.slots[i];
                slot.key = key;
                slot.generation = slot.generation.wrapping_add(1);
                slot.state = WAITING;
                slot.waker = Some(waker);
                i
            }
            None => {
                let index = inner.slots.len();
                inner.slots.push(Slot {
                    key,
                    generation: 1,
                    state: WAITING,
                    waker: Some(waker),
                });
                index
            }
        };
        let generation = inner.slots[index].generation;
        inner
            .queues
            .entry(key)
            .or_default()
            .push_back((index, generation));
        Ticket::new(key, index, generation)
    }

    /// Wakes at most one live waiter for `key`.
    pub fn wake_one(&self, key: u64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let mut waker = None;
        let Inner { slots, queues } = &mut *inner;
        if let Some(queue) = queues.get_mut(&key) {
            while let Some((index, generation)) = queue.pop_front() {
                let slot = &mut slots[index];
                if slot.generation == generation && slot.state == WAITING {
                    waker = slot.waker.take();
                    slot.state = FREE;
                    slot.generation = slot.generation.wrapping_add(1);
                    break;
                }
            }
        }
        drop(inner);
        match waker {
            Some(w) => {
                w.wake();
                true
            }
            None => false,
        }
    }

    /// Cancels a live ticket. Returns `true` only when the ticket was live.
    pub fn cancel(&self, ticket: Ticket) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let Some(slot) = inner.slots.get_mut(ticket.index) else {
            return false;
        };
        if slot.key != ticket.key || slot.generation != ticket.generation || slot.state != WAITING {
            return false;
        }
        let waker = slot.waker.take();
        slot.state = FREE;
        slot.generation = slot.generation.wrapping_add(1);
        drop(inner);
        drop(waker);
        true
    }
}
