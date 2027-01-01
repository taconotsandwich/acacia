use crate::{Sphere, Vector3};

#[test]
fn contains_point_includes_the_surface() {
    let sphere = Sphere::new(Vector3::new(1.0, 0.0, 0.0), 2.0);
    assert_eq!(sphere.center, Vector3::new(1.0, 0.0, 0.0));
    assert_eq!(sphere.radius, 2.0);
    assert!(sphere.contains_point(Vector3::new(1.0, 1.0, 1.0)));
    assert!(sphere.contains_point(Vector3::new(3.0, 0.0, 0.0)));
    assert!(!sphere.contains_point(Vector3::new(3.1, 0.0, 0.0)));
}

#[test]
fn closest_point_clamps_to_the_surface_from_outside() {
    let sphere = Sphere::new(Vector3::new(1.0, 0.0, 0.0), 2.0);
    assert_eq!(
        sphere.closest_point(Vector3::new(1.0, 0.0, 10.0)),
        Vector3::new(1.0, 0.0, 2.0)
    );
    assert_eq!(
        sphere.closest_point(Vector3::new(1.5, 0.5, 0.0)),
        Vector3::new(1.5, 0.5, 0.0)
    );
    assert_eq!(
        sphere.closest_point(Vector3::new(3.0, 0.0, 0.0)),
        Vector3::new(3.0, 0.0, 0.0)
    );
}
