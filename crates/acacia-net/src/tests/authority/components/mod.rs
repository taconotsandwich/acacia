use super::*;

#[test]
fn velocity_zero_is_zero() {
    assert_eq!(Velocity::zero().magnitude(), 0.0);
}

#[test]
fn velocity_magnitude() {
    let v = Velocity::new(Vec3::new(3.0, 4.0, 0.0));
    assert!((v.magnitude() - 5.0).abs() < 1e-5);
}

#[test]
fn health_default_full() {
    let h = Health::default();
    assert_eq!(h.current, 100.0);
    assert_eq!(h.max, 100.0);
    assert!(!h.is_dead());
}

#[test]
fn health_is_dead_at_or_below_zero() {
    assert!(Health::new(0.0, 100.0).is_dead());
    assert!(Health::new(-10.0, 100.0).is_dead());
    assert!(!Health::new(1.0, 100.0).is_dead());
}
