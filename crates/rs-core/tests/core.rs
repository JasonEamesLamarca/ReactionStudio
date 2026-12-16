use rs_core::{CancelToken, Error, time::Ns};

#[test]
fn ns_arithmetic_and_conversion() {
    let a = Ns::from_millis(1500);
    let b = Ns::from_secs_f64(0.5);
    assert_eq!(a - b, Ns::from_millis(1000));
    assert_eq!((a + b).as_secs_f64(), 2.0);
    assert!(b < a);
    assert_eq!(Ns(0).as_millis(), 0);
}

#[test]
fn ns_serializes_as_plain_integer() {
    let s = serde_json::to_string(&Ns(123)).unwrap();
    assert_eq!(s, "123");
}

#[test]
fn cancel_token_is_shared() {
    let t = CancelToken::new();
    let t2 = t.clone();
    assert!(!t.is_cancelled());
    t2.cancel();
    assert!(t.is_cancelled());
    assert!(matches!(t.check(), Err(Error::Cancelled)));
}
