//! Session clocks: real monotonic time for recording, virtual time for deterministic tests.
use rs_core::time::Ns;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

pub trait Clock: Send + Sync {
    /// Time since the clock's origin.
    fn now(&self) -> Ns;
}

/// Monotonic wall clock (never jumps with system time changes).
#[derive(Debug)]
pub struct MonotonicClock(Instant);

impl MonotonicClock {
    pub fn new() -> Self {
        MonotonicClock(Instant::now())
    }
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for MonotonicClock {
    fn now(&self) -> Ns {
        Ns(self.0.elapsed().as_nanos() as i64)
    }
}

/// Manually advanced clock for tests and offline simulation.
#[derive(Debug, Default)]
pub struct VirtualClock(AtomicI64);

impl VirtualClock {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn advance(&self, d: Ns) {
        self.0.fetch_add(d.0, Ordering::SeqCst);
    }
    pub fn set(&self, t: Ns) {
        self.0.store(t.0, Ordering::SeqCst);
    }
}

impl Clock for VirtualClock {
    fn now(&self) -> Ns {
        Ns(self.0.load(Ordering::SeqCst))
    }
}
