use super::*;

#[test]
fn bitset_set_and_test() {
    let mut bs = VisibilityBitset3D::new();
    bs.set(0, true);
    bs.set(63, true);
    bs.set(64, true);
    bs.set(127, true);

    assert!(bs.test(0));
    assert!(bs.test(63));
    assert!(bs.test(64));
    assert!(bs.test(127));
    assert!(!bs.test(1));
    assert!(!bs.test(65));
}

#[test]
fn bitset_clear() {
    let mut bs = VisibilityBitset3D::new();
    bs.set(10, true);
    bs.set(100, true);
    assert!(bs.test(10));
    bs.clear();
    assert!(!bs.test(10));
    assert!(!bs.test(100));
}

#[test]
fn bitset_resize() {
    let mut bs = VisibilityBitset3D::new();
    bs.resize(200);
    assert!(bs.bits.len() >= 4); // 200/64 = 3.125 -> 4 words
    bs.set(199, true);
    assert!(bs.test(199));
}

#[test]
fn bitset_out_of_range_returns_false() {
    let bs = VisibilityBitset3D::new();
    assert!(!bs.test(9999));
}

#[test]
fn bitset_word_boundary_63_64() {
    let mut bs = VisibilityBitset3D::new();
    bs.set(63, true);
    bs.set(64, true);
    assert!(bs.test(63));
    assert!(bs.test(64));
    assert!(!bs.test(62));
    assert!(!bs.test(65));
}

#[test]
fn bounding_sphere_identity_transform() {
    let bounds = BoundingBox {
        min: [-1.0, -1.0, -1.0],
        max: [1.0, 1.0, 1.0],
    };
    let transform = GlobalTransform3D::identity();
    let (center, radius) = bounding_sphere(&bounds, &transform);
    assert!((center - Vec3::ZERO).length() < 1e-5);
    assert!((radius - 3.0f32.sqrt()).abs() < 1e-5);
}

#[test]
fn bounding_sphere_scaled_transform() {
    let bounds = BoundingBox {
        min: [-1.0, -1.0, -1.0],
        max: [1.0, 1.0, 1.0],
    };
    let transform = GlobalTransform3D {
        scale: Vec3::new(2.0, 2.0, 2.0),
        ..GlobalTransform3D::identity()
    };
    let (_, radius) = bounding_sphere(&bounds, &transform);
    assert!((radius - 2.0 * 3.0f32.sqrt()).abs() < 1e-5);
}

#[test]
fn bounding_sphere_translated_transform() {
    let bounds = BoundingBox {
        min: [0.0, 0.0, 0.0],
        max: [2.0, 2.0, 2.0],
    };
    let transform = GlobalTransform3D {
        position: Vec3::new(10.0, 0.0, 0.0),
        ..GlobalTransform3D::identity()
    };
    let (center, _) = bounding_sphere(&bounds, &transform);
    assert!((center.x - 11.0).abs() < 1e-5);
    assert!((center.y - 1.0).abs() < 1e-5);
    assert!((center.z - 1.0).abs() < 1e-5);
}
