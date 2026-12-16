//! The stage check's contrast measure: standard deviation of grey levels, 0..1 (as ImageMagick's
//! `%[fx:standard_deviation]` after `-colorspace Gray`).
use rs_e2e::grey_stddev;

fn bgra(px: &[[u8; 3]]) -> Vec<u8> {
    px.iter().flat_map(|[r, g, b]| [*b, *g, *r, 255]).collect()
}

#[test]
fn flat_image_has_no_contrast() {
    assert_eq!(grey_stddev(&bgra(&[[40, 40, 40]; 100])), 0.0);
}

#[test]
fn black_and_white_halves_give_one_half() {
    let mut px = vec![[0, 0, 0]; 50];
    px.extend(vec![[255, 255, 255]; 50]);
    assert!((grey_stddev(&bgra(&px)) - 0.5).abs() < 1e-9);
}

#[test]
fn grey_weighs_green_most() {
    // a red/green split differs in grey less than black/white, but is far from flat
    let mut px = vec![[255, 0, 0]; 50];
    px.extend(vec![[0, 255, 0]; 50]);
    let s = grey_stddev(&bgra(&px));
    assert!(s > 0.1 && s < 0.5, "{s}");
}

#[test]
fn empty_buffer_is_zero() {
    assert_eq!(grey_stddev(&[]), 0.0);
}
