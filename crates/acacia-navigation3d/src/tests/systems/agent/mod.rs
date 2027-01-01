use super::*;

#[test]
fn horizontal_distance_ignores_y_axis() {
    let a = Vector3::new(0.0, 0.0, 0.0);
    let b = Vector3::new(3.0, 100.0, 4.0);
    assert!((horizontal_distance(a, b) - 5.0).abs() < 1e-5);
}
