//! Device time to session time.
//!
//! A device reports when it captured something on its own clock (a sample counter, camera packet
//! timestamps with any epoch). We also note the session clock when the data reaches us. That
//! observation is always late (buffering, callback scheduling), by a varying amount. The mapper
//! keeps a fixed offset (session = device + offset), anchored on the earliest-arriving data:
//! - during the first 1 s of device time (acquisition) the anchor follows every observation that
//!   is earlier than its mapped time, so nothing is ever stamped after it was seen (a delayed
//!   first callback used to bias a whole session by up to 20 ms);
//! - after that, an observation *earlier* than its mapped time by more than 20 ms re-anchors at
//!   once;
//! - otherwise it looks at the smallest lateness over each 1 s of device time, and re-anchors when
//!   even that exceeds 20 ms (the device clock runs slow, or data was lost), or is below -2 ms
//!   (the device clock runs fast).
//!
//! Between re-anchors mapped times advance exactly with the device clock, so audio chunk times
//! stay continuous. The drift estimate compares the smallest lateness of the first and the latest
//! completed windows.
use rs_core::time::Ns;

const THRESHOLD_NS: i64 = 20_000_000;
const WINDOW_NS: i64 = 1_000_000_000;
/// A window whose smallest lateness is below this shows that the mapping runs late.
const EARLY_NS: i64 = -2_000_000;

#[derive(Debug, Default, Clone)]
pub struct Mapper {
    /// session_ns - device_ns; `None` until the first observation.
    offset: Option<i64>,
    win_start: i64,
    win_min: i64,
    /// (device ns at window end, offset + smallest lateness) of the first and latest windows.
    first: Option<(i64, i64)>,
    latest: Option<(i64, i64)>,
    reanchors: u64,
    /// The first window (acquisition) has completed.
    locked: bool,
}

impl Mapper {
    pub fn new() -> Mapper {
        Mapper::default()
    }

    /// Note that data the device stamped `device_us` (µs, any epoch) was seen at `observed`.
    pub fn observe(&mut self, device_us: i64, observed: Ns) {
        let dev = device_us.saturating_mul(1000);
        let Some(off) = self.offset else {
            self.offset = Some(observed.0 - dev);
            self.win_start = dev;
            self.win_min = 0;
            return;
        };
        let err = observed.0 - (dev + off);
        if !self.locked {
            // acquisition: the offset is the smallest lateness seen so far
            if err < 0 {
                self.offset = Some(off + err);
            }
            if dev - self.win_start >= WINDOW_NS {
                let point = (dev, self.offset.unwrap_or(off));
                self.first = Some(point);
                self.latest = Some(point);
                self.win_start = dev;
                self.win_min = i64::MAX;
                self.locked = true;
            }
            return;
        }
        if err < -THRESHOLD_NS {
            self.offset = Some(off + err);
            self.reanchors += 1;
            self.win_start = dev;
            self.win_min = 0;
            return;
        }
        self.win_min = self.win_min.min(err);
        if dev - self.win_start >= WINDOW_NS {
            let m = self.win_min;
            if !(EARLY_NS..=THRESHOLD_NS).contains(&m) {
                self.offset = Some(off + m);
                self.reanchors += 1;
            }
            let point = (dev, off + m);
            self.first.get_or_insert(point);
            self.latest = Some(point);
            self.win_start = dev;
            self.win_min = i64::MAX;
        }
    }

    /// Session time of device time `device_us`. Before the first observation this is the device
    /// time itself.
    pub fn map(&self, device_us: i64) -> Ns {
        Ns(device_us.saturating_mul(1000) + self.offset.unwrap_or(0))
    }

    pub fn is_anchored(&self) -> bool {
        self.offset.is_some()
    }

    /// How fast the device clock runs against the session clock, in parts per million (positive:
    /// the device clock is fast). 0 until two 1 s windows have completed.
    pub fn drift_ppm(&self) -> f64 {
        match (self.first, self.latest) {
            (Some((d0, a0)), Some((d1, a1))) if d1 > d0 => -((a1 - a0) as f64) / (d1 - d0) as f64 * 1e6,
            _ => 0.0,
        }
    }

    /// Times the offset was moved after acquisition (the first 1 s).
    pub fn reanchors(&self) -> u64 {
        self.reanchors
    }
}
