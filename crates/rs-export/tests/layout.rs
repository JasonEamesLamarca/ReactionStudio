//! Geometry of the styled PiP, split and side-by-side layouts (pure functions, no media).
use rs_export::layout::{Crop, Geometry, Layout, PipShape, crop_rect, halves, pip_mask, pip_plan};

#[test]
fn pip_mask_circle() {
    let (w, h) = (200u32, 120u32);
    let m = pip_mask(w, h, PipShape::Circle);
    assert_eq!(m.len(), (w * h) as usize);
    let at = |x: u32, y: u32| m[(y * w + x) as usize];
    assert_eq!(at(w / 2, h / 2), 255);
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        assert_eq!(at(x, y), 0, "corner ({x},{y})");
    }
    // a circle of the shorter side, centred
    let r = h as f64 / 2.0;
    let inside: f64 = m.iter().map(|&a| a as f64 / 255.0).sum();
    let want = std::f64::consts::PI * r * r;
    assert!((inside - want).abs() / want < 0.02, "area {inside} vs {want}");
}

#[test]
fn pip_mask_rounded_radius_zero_is_rect() {
    let m = pip_mask(64, 36, PipShape::Rounded { radius_frac: 0.0 });
    assert!(m.iter().all(|&a| a == 255));
    let r = pip_mask(64, 36, PipShape::Rect);
    assert!(r.iter().all(|&a| a == 255));
    // a real radius clears the corners only
    let m = pip_mask(64, 36, PipShape::Rounded { radius_frac: 0.25 });
    assert_eq!(m[0], 0);
    assert_eq!(m[(18 * 64 + 32) as usize], 255);
    assert_eq!(m[(18 * 64) as usize], 255, "edge middle is inside");
}

#[test]
fn crop_rect_zoom2_centre() {
    let c = Crop {
        zoom: 2.0,
        cx: 0.5,
        cy: 0.5,
    };
    assert_eq!(crop_rect(1280, 720, &c), (320, 180, 640, 360));
    assert_eq!(crop_rect(1280, 720, &Crop::default()), (0, 0, 1280, 720));
}

#[test]
fn crop_rect_pan_clamped_at_edge() {
    let c = Crop {
        zoom: 4.0,
        cx: 1.0,
        cy: 1.0,
    };
    let (x, y, w, h) = crop_rect(1280, 720, &c);
    assert_eq!((w, h), (320, 180));
    assert_eq!((x, y), (960, 540));
    // out-of-range values are clamped, never outside the picture
    let c = Crop {
        zoom: 9.0,
        cx: -3.0,
        cy: 7.0,
    };
    let (x, y, w, h) = crop_rect(1280, 720, &c);
    assert!(x + w <= 1280 && y + h <= 720 && w >= 2 && h >= 2);
    assert_eq!((x % 2, y % 2, w % 2, h % 2), (0, 0, 0, 0));
}

#[test]
fn halves_split_and_sbs() {
    // split: each picture fills half the width (cropped to fill)
    let (a, b) = halves(1920, 1080, (1920, 1080), (1280, 720), true);
    assert_eq!(a, [0, 0, 960, 1080]);
    assert_eq!(b, [960, 0, 960, 1080]);
    // side by side: equal height, letterboxed
    let (a, b) = halves(1920, 1080, (1920, 1080), (1280, 720), false);
    assert_eq!(a, [0, 270, 960, 540]);
    assert_eq!(b, [960, 270, 960, 540]);
    // a 4:3 camera next to 16:9 source: centred as a pair
    let (a, b) = halves(1920, 1080, (1920, 1080), (640, 480), false);
    assert_eq!(a[3], b[3], "equal heights");
    assert_eq!(a[0] + a[2], b[0], "adjacent");
    let right = 1920 - (b[0] + b[2]);
    assert!(a[0].abs_diff(right) <= 2, "centred: {a:?} {b:?}");
    assert_eq!((a[0] % 2, a[1] % 2, b[0] % 2), (0, 0, 0), "even-aligned");
}

/// Review I-4: zoom brings the face closer; it must not shrink the PiP box. The "never
/// upscaled" cap is the camera's own width, not the width of the zoomed-in crop.
#[test]
fn zoom_keeps_the_pip_size() {
    let g = Geometry {
        out: (1920, 1080),
        src: (1920, 1080),
        cam: (640, 480),
    };
    let with_zoom = |zoom: f32| {
        let Layout::Pip {
            pos,
            margin_px,
            opacity,
            shape,
            border,
            shadow,
            ..
        } = Layout::default()
        else {
            unreachable!()
        };
        let l = Layout::Pip {
            pos,
            width_frac: 0.4,
            margin_px,
            opacity,
            shape,
            border,
            shadow,
            crop: Crop {
                zoom,
                cx: 0.5,
                cy: 0.5,
            },
        };
        pip_plan(&l, &g).unwrap().pip
    };
    let one = with_zoom(1.0);
    assert_eq!((one.2, one.3), (640, 480));
    for z in [2.0, 4.0] {
        let p = with_zoom(z);
        assert_eq!((p.2, p.3), (640, 480), "zoom {z}");
    }
}
