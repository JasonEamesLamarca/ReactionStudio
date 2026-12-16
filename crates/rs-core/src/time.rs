//! Nanosecond time values on the session clock or a media timeline.
use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ns(pub i64);

impl Ns {
    pub const ZERO: Ns = Ns(0);
    pub fn from_millis(ms: i64) -> Self {
        Ns(ms * 1_000_000)
    }
    pub fn from_secs_f64(s: f64) -> Self {
        Ns((s * 1e9).round() as i64)
    }
    pub fn as_secs_f64(self) -> f64 {
        self.0 as f64 / 1e9
    }
    pub fn as_millis(self) -> i64 {
        self.0 / 1_000_000
    }
}

impl Add for Ns {
    type Output = Ns;
    fn add(self, o: Ns) -> Ns {
        Ns(self.0 + o.0)
    }
}

impl Sub for Ns {
    type Output = Ns;
    fn sub(self, o: Ns) -> Ns {
        Ns(self.0 - o.0)
    }
}
