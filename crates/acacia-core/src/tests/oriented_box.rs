use glam::{Quat, Vec3};

use crate::OrientedBox;

fn turned() -> OrientedBox {
    OrientedBox::new(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::new(2.0, 0.5, 0.5),
        Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
    )
}

#[test]
fn contains_point_follows_the_rotation() {
    let oriented_box = turned();
    assert!(oriented_box.contains_point(Vec3::new(0.0, 0.0, 11.5)));
    assert!(oriented_box.contains_point(Vec3::new(0.4, 0.4, 8.5)));
    assert!(!oriented_box.contains_point(Vec3::new(1.5, 0.0, 10.0)));
    assert!(!oriented_box.contains_point(Vec3::new(0.0, 0.6, 10.0)));
    assert!(!oriented_box.contains_point(Vec3::new(0.0, 0.0, 12.5)));
}

#[test]
fn closest_point_clamps_in_the_box_frame() {
    let oriented_box = turned();
    let outside = oriented_box.closest_point(Vec3::new(3.0, 0.0, 14.0));
    assert!(outside.abs_diff_eq(Vec3::new(0.5, 0.0, 12.0), 1e-5), "{outside:?}");
    let inside = Vec3::new(0.1, -0.2, 9.0);
    assert!(oriented_box.closest_point(inside).abs_diff_eq(inside, 1e-5));
}

#[test]
fn corners_span_every_sign_combination() {
    let axis_aligned = OrientedBox::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY);
    let corners = axis_aligned.corners();
    assert_eq!(corners[0], Vec3::ZERO);
    assert_eq!(corners[1], Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(corners[2], Vec3::new(0.0, 4.0, 0.0));
    assert_eq!(corners[4], Vec3::new(0.0, 0.0, 6.0));
    assert_eq!(corners[7], Vec3::new(2.0, 4.0, 6.0));
    for (index, corner) in turned().corners().into_iter().enumerate() {
        assert!((corner.z - 10.0).abs() > 1.9, "corner {index} {corner:?}");
        assert!((corner.x.abs() - 0.5).abs() < 1e-5, "corner {index} {corner:?}");
    }
}
