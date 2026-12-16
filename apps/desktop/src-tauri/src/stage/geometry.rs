//! Stage geometry shared by every platform: where a frame goes inside the stage area, in
//! physical pixels.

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
