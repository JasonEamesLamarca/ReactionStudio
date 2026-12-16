//! Stage geometry shared by every platform: where a frame goes inside the stage area, in
//! physical pixels.

/// Where a `frame` (width, height) goes inside an `area` (width, height), both in physical
/// pixels: as large as fits, aspect ratio kept, centred. `(x, y, width, height)`; all zero when
/// either size is empty.
pub fn fit(frame: (u32, u32), area: (i32, i32)) -> (i32, i32, i32, i32) {
    let (fw, fh) = (frame.0 as f64, frame.1 as f64);
    let (aw, ah) = (area.0.max(0), area.1.max(0));
    if fw <= 0.0 || fh <= 0.0 || aw == 0 || ah == 0 {
        return (0, 0, 0, 0);
    }
    let k = (aw as f64 / fw).min(ah as f64 / fh);
    let (w, h) = (
        ((fw * k).round() as i32).min(aw),
        ((fh * k).round() as i32).min(ah),
    );
    ((aw - w) / 2, (ah - h) / 2, w, h)
}

/// A size in logical (CSS) pixels as physical pixels at display `scale` (1.5 at 150 %).
pub fn area_px(logical: (f64, f64), scale: f64) -> (i32, i32) {
    (
        (logical.0 * scale).round() as i32,
        (logical.1 * scale).round() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_letterboxes_wide_into_tall() {
        // 1920x1080 into 800x800: full width, centred vertically
        assert_eq!(fit((1920, 1080), (800, 800)), (0, 175, 800, 450));
    }

    #[test]
    fn fit_pillarboxes_tall_into_wide() {
        // 1080x1920 into 1600x900: full height, centred horizontally
        assert_eq!(fit((1080, 1920), (1600, 900)), (547, 0, 506, 900));
    }

    #[test]
    fn fit_of_nothing_is_empty() {
        assert_eq!(fit((0, 0), (800, 600)), (0, 0, 0, 0));
        assert_eq!(fit((640, 360), (0, 0)), (0, 0, 0, 0));
    }

    #[test]
    fn area_at_150_and_200_percent_is_physical() {
        assert_eq!(area_px((800.0, 450.0), 1.5), (1200, 675));
        assert_eq!(area_px((800.0, 450.0), 2.0), (1600, 900));
        assert_eq!(area_px((800.0, 450.0), 1.0), (800, 450));
    }
}
