//! Biquad filters (RBJ cookbook): the voice high-pass and the optional three-band EQ.
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_1_SQRT_2, PI};

/// RBJ biquad, transposed direct form II.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(b: [f32; 3], a0: f32, a1: f32, a2: f32) -> Self {
        Biquad {
            b: b.map(|v| v / a0),
            a: [a1 / a0, a2 / a0],
            z: [0.0; 2],
        }
    }

    fn w(sr: u32, hz: f32) -> (f32, f32) {
        let w = 2.0 * PI * hz / sr as f32;
        (w.cos(), w.sin())
    }

    pub fn highpass(sr: u32, hz: f32) -> Self {
        let (c, s) = Self::w(sr, hz);
        let alpha = s * FRAC_1_SQRT_2; // Q = 1/sqrt(2)
        Self::new(
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
            1.0 + alpha,
            -2.0 * c,
            1.0 - alpha,
        )
    }

    pub fn lowpass(sr: u32, hz: f32) -> Self {
        let (c, s) = Self::w(sr, hz);
        let alpha = s * FRAC_1_SQRT_2;
        Self::new(
            [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            1.0 + alpha,
            -2.0 * c,
            1.0 - alpha,
        )
    }

    pub fn peaking(sr: u32, hz: f32, q: f32, gain_db: f32) -> Self {
        let (c, s) = Self::w(sr, hz);
        let a = 10f32.powf(gain_db / 40.0);
        let alpha = s / (2.0 * q);
        Self::new(
            [1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a],
            1.0 + alpha / a,
            -2.0 * c,
            1.0 - alpha / a,
        )
    }

    /// Shelf slope S = 1.
    fn shelf(sr: u32, hz: f32, gain_db: f32, high: bool) -> Self {
        let (c, s) = Self::w(sr, hz);
        let a = 10f32.powf(gain_db / 40.0);
        let alpha = s * FRAC_1_SQRT_2; // S = 1
        let k = 2.0 * a.sqrt() * alpha;
        if high {
            Self::new(
                [
                    a * ((a + 1.0) + (a - 1.0) * c + k),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                    a * ((a + 1.0) + (a - 1.0) * c - k),
                ],
                (a + 1.0) - (a - 1.0) * c + k,
                2.0 * ((a - 1.0) - (a + 1.0) * c),
                (a + 1.0) - (a - 1.0) * c - k,
            )
        } else {
            Self::new(
                [
                    a * ((a + 1.0) - (a - 1.0) * c + k),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                    a * ((a + 1.0) - (a - 1.0) * c - k),
                ],
                (a + 1.0) + (a - 1.0) * c + k,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - k,
            )
        }
    }

    pub fn low_shelf(sr: u32, hz: f32, gain_db: f32) -> Self {
        Self::shelf(sr, hz, gain_db, false)
    }

    pub fn high_shelf(sr: u32, hz: f32, gain_db: f32) -> Self {
        Self::shelf(sr, hz, gain_db, true)
    }

    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// 4th-order high-pass (two cascaded Butterworth-Q biquads): rumble and handling noise out.
#[derive(Clone, Debug)]
pub struct HighPass([Biquad; 2]);

impl HighPass {
    pub fn new(sr: u32, hz: f32) -> Self {
        HighPass([Biquad::highpass(sr, hz), Biquad::highpass(sr, hz)])
    }

    pub fn process(&mut self, x: &mut [f32]) {
        let [a, b] = &mut self.0;
        for v in x.iter_mut() {
            *v = b.run(a.run(*v));
        }
    }
}

/// Optional voice EQ: low shelf 150 Hz, presence peak 3 kHz (Q 1), high shelf 8 kHz. All 0 dB is
/// a bypass.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct EqParams {
    pub low_db: f32,
    pub presence_db: f32,
    pub high_db: f32,
}

#[derive(Clone, Debug)]
pub struct Eq {
    bands: Vec<Biquad>,
}

impl Eq {
    pub fn new(sr: u32, p: &EqParams) -> Self {
        let mut bands = Vec::new();
        if p.low_db != 0.0 {
            bands.push(Biquad::low_shelf(sr, 150.0, p.low_db));
        }
        if p.presence_db != 0.0 {
            bands.push(Biquad::peaking(sr, 3000.0, 1.0, p.presence_db));
        }
        if p.high_db != 0.0 {
            bands.push(Biquad::high_shelf(sr, 8000.0, p.high_db));
        }
        Eq { bands }
    }

    pub fn is_flat(&self) -> bool {
        self.bands.is_empty()
    }

    pub fn process(&mut self, x: &mut [f32]) {
        for b in &mut self.bands {
            for v in x.iter_mut() {
                *v = b.run(*v);
            }
        }
    }
}
