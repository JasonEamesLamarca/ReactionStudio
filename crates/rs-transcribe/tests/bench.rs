//! The speed measurement on a real model (the `tiny` model in the user cache).
use rs_core::{CancelToken, Error};
use rs_transcribe::bench::{measure, speed_factor};
use rs_transcribe::models::{default_model_dir, default_threads, ensure_model};

#[test]
fn measures_tiny() {
    let model = ensure_model("tiny", &default_model_dir().unwrap(), true).unwrap();
    let s = measure(&model, default_threads(), &CancelToken::new()).unwrap();
    eprintln!("{s:?}");
    assert!(
        s.load_s > 0.0 && s.encode_s > 0.0 && s.decode_step_s > 0.0,
        "{s:?}"
    );
    assert!(
        s.decode_step_s < s.encode_s,
        "one decoder step is cheaper than the encoder: {s:?}"
    );
    assert_eq!(s.speed, speed_factor(s.encode_s, s.decode_step_s));
    assert!(s.speed > 0.2, "{s:?}");
    let c = CancelToken::new();
    c.cancel();
    assert!(matches!(measure(&model, 1, &c), Err(Error::Cancelled)));
}
