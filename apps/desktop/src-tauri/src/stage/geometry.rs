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

/// Smallest stage height (px) while the webview asks for more than its share of the window.
pub const MIN_STAGE: i32 = 180;

/// Height of the stage in a client area `client` pixels high when the webview below it asks for
/// `panel` pixels (Layout A, ADR-0010). `panel <= 0` (not reported yet) splits the area in half.
/// The stage never gets less than [`MIN_STAGE`], or half the area when the window is shorter
/// than twice that; the webview scrolls what does not fit.
pub fn split(client: i32, panel: i32) -> i32 {
    let client = client.max(0);
    if panel <= 0 {
        return client / 2;
    }
    let floor = MIN_STAGE.min(client / 2);
    (client - panel).max(floor)
}

/// The webview height the page reported (`css` px) in physical pixels for a window at `dpi`
/// (96 = 100 %; 0 = unknown, then the page's last reported scale `scale_milli`/1000 is used).
/// Rounded up so the bar is never cut.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn panel_physical(css: i32, dpi: u32, scale_milli: i32) -> i32 {
    let scale = if dpi > 0 {
        dpi as f64 / 96.0
    } else {
        scale_milli.max(1000) as f64 / 1000.0
    };
    (css as f64 * scale).ceil() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Final review I2: the webview height the page reports (CSS px) becomes physical pixels at
    /// the window's current DPI (96 = 100 %), so moving to a 150 % monitor gives it 1.5× the pixels.
    #[test]
    fn panel_css_becomes_physical_pixels_at_the_window_dpi() {
        assert_eq!(panel_physical(120, 96, 1000), 120);
        assert_eq!(panel_physical(120, 144, 1000), 180);
        assert_eq!(panel_physical(121, 120, 1000), 152); // 151.25 rounds up: never cut the bar
        assert_eq!(panel_physical(0, 144, 1000), 0); // not reported yet
        // no DPI from the window: the scale the page last reported (x1000)
        assert_eq!(panel_physical(120, 0, 1500), 180);
    }

    #[test]
    fn split_gives_the_stage_what_the_panel_does_not_need() {
        assert_eq!(split(800, 120), 680);
        assert_eq!(split(800, 0), 400); // not reported yet: half and half
        assert_eq!(split(800, -5), 400);
    }

    #[test]
    fn split_keeps_a_minimum_stage() {
        assert_eq!(split(400, 300), 180);
        assert_eq!(split(100, 80), 50); // window shorter than 2 x MIN_STAGE: half
        assert_eq!(split(0, 50), 0);
    }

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
