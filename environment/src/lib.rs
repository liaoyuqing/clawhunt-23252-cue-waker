//! Cue async wait registry.
//!
//! A registry maps opaque `u64` keys to waiters. Each registration returns a
//! [`Ticket`]. Every live ticket is woken or cancelled at most once:
//!
//! * [`Registry::wake_one`] claims at most one live waiter for a key and calls
//!   its waker exactly once, outside every internal lock. It returns `true`
//!   if and only if a waiter was claimed.
//! * [`Registry::cancel`] revokes a live ticket and returns `true` if and only
//!   if the ticket was still live. A cancelled ticket never produces a wake.
//! * Tickets are opaque and `Copy`. A ticket whose waiter was woken or
//!   cancelled never affects a later registration, even after its slot is
//!   reused.
//!
//! The public API is frozen: the starter implementation in `src/registry/` is
//! correct but serializes every operation behind one global mutex.

mod registry;

pub use registry::{Registry, Ticket};
