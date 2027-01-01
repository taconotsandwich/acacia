use crate::{Capsule, Vector3};

fn upright() -> Capsule {
    Capsule::new(Vector3::ZERO, Vector3::new(0.0, 4.0, 0.0), 1.0)
}

#[test]
fn contains_point_covers_the_cylinder_and_both_caps() {
    let capsule = upright();
    assert_eq!(capsule.start, Vector3::ZERO);
    assert_eq!(capsule.end, Vector3::new(0.0, 4.0, 0.0));
    assert_eq!(capsule.radius, 1.0);
    assert!(capsule.contains_point(Vector3::new(1.0, 2.0, 0.0)));
    assert!(capsule.contains_point(Vector3::new(0.0, 5.0, 0.0)));
    assert!(capsule.contains_point(Vector3::new(0.0, -1.0, 0.0)));
    assert!(!capsule.contains_point(Vector3::new(0.0, 5.1, 0.0)));
    assert!(!capsule.contains_point(Vector3::new(0.8, -0.8, 0.0)));
    assert!(!capsule.contains_point(Vector3::new(1.1, 2.0, 0.0)));
}

#[test]
fn closest_point_clamps_to_the_side_and_the_caps() {
    let capsule = upright();
    assert_eq!(
        capsule.closest_point(Vector3::new(5.0, 2.0, 0.0)),
        Vector3::new(1.0, 2.0, 0.0)
    );
    assert_eq!(
        capsule.closest_point(Vector3::new(0.0, 9.0, 0.0)),
        Vector3::new(0.0, 5.0, 0.0)
    );
    assert_eq!(
        capsule.closest_point(Vector3::new(0.0, 0.0, -3.0)),
        Vector3::new(0.0, 0.0, -1.0)
    );
    assert_eq!(
        capsule.closest_point(Vector3::new(0.5, 3.0, 0.0)),
        Vector3::new(0.5, 3.0, 0.0)
    );
}
