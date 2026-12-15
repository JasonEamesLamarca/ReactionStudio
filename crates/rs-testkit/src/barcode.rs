//! 32-cell barcode (8 columns x 4 rows) in the top quarter of a region of a luma plane.
//! Bits 0..24 carry the index, bits 24..32 a check byte, so misreads are rejected.

pub const COLS: usize = 8;
pub const ROWS: usize = 4;
const HI: u8 = 235;
const LO: u8 = 16;

fn check_byte(index: u32) -> u32 {
    ((index & 0xff) ^ ((index >> 8) & 0xff) ^ ((index >> 16) & 0xff) ^ 0xA5) & 0xff
}

fn word(index: u32) -> u32 {
    (index & 0x00ff_ffff) | (check_byte(index & 0x00ff_ffff) << 24)
}

/// Cell rectangle (x0, y0, x1, y1) inside a region of size w x h at (x, y).
fn cell(x: usize, y: usize, w: usize, h: usize, bit: usize) -> (usize, usize, usize, usize) {
    let band_h = h / 4;
    let (r, c) = (bit / COLS, bit % COLS);
    (
        x + c * w / COLS,
        y + r * band_h / ROWS,
        x + (c + 1) * w / COLS,
        y + (r + 1) * band_h / ROWS,
    )
}

/// Draw `index` (< 2^24) into the luma plane `y` (stride `stride`) inside region (x, y0, w, h).
pub fn draw(luma: &mut [u8], stride: usize, x: usize, y0: usize, w: usize, h: usize, index: u32) {
    let wd = word(index);
    for bit in 0..COLS * ROWS {
        let v = if wd >> bit & 1 == 1 { HI } else { LO };
        let (x0, ya, x1, yb) = cell(x, y0, w, h, bit);
        for row in ya..yb {
            luma[row * stride + x0..row * stride + x1].fill(v);
        }
    }
}

/// Read the barcode from region (x, y0, w, h); `None` if the check byte does not match.
pub fn read(luma: &[u8], stride: usize, x: usize, y0: usize, w: usize, h: usize) -> Option<u32> {
    let mut wd = 0u32;
    for bit in 0..COLS * ROWS {
        let (x0, ya, x1, yb) = cell(x, y0, w, h, bit);
        // sample the inner half of the cell to stay clear of edge ringing
        let (dx, dy) = ((x1 - x0) / 4, (yb - ya) / 4);
        let (mut sum, mut n) = (0u64, 0u64);
        for row in ya + dy..yb.saturating_sub(dy).max(ya + dy + 1) {
            for col in x0 + dx..x1.saturating_sub(dx).max(x0 + dx + 1) {
                sum += luma[row * stride + col] as u64;
                n += 1;
            }
        }
        if n > 0 && sum / n > 126 {
            wd |= 1 << bit;
        }
    }
    let index = wd & 0x00ff_ffff;
    (wd >> 24 == check_byte(index)).then_some(index)
}
