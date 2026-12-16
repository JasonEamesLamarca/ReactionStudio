//! Device-to-session timestamp mapper, on every platform (tests/mic.rs holds the Linux-only ones).
use rs_capture::Mapper;
use rs_core::time::Ns;

/// The first observation arrives late (a delayed first callback under load), every later one on
/// time. Data cannot be seen before it was captured, so after at most one 1 s window the mapping
/// must stop stamping chunks in the future (review finding I3: a 10–20 ms late anchor used to
/// bias the whole session).
#[test]
fn late_first_observation_is_corrected() {
    for late_ms in [5i64, 10, 15, 19] {
        let mut m = Mapper::new();
        for k in 0..300i64 {
            let sess = k * 10_000_000;
            let dev_us = sess / 1000;
            let seen = if k == 0 { sess + late_ms * 1_000_000 } else { sess };
            m.observe(dev_us, Ns(seen));
            if sess >= 1_500_000_000 {
                let ahead_ms = (m.map(dev_us).0 - seen) as f64 / 1e6;
                assert!(
                    ahead_ms <= 2.0,
                    "first observation {late_ms} ms late: chunk at {} s stamped {ahead_ms} ms after it was seen",
                    sess as f64 / 1e9
                );
            }
        }
    }
}
