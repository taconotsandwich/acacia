use crate::engine::ToGlam;
use crate::{OrientedBox, Quaternion, Vector3};

fn turned() -> OrientedBox {
    OrientedBox::new(
        Vector3::new(0.0, 0.0, 10.0),
        Vector3::new(2.0, 0.5, 0.5),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Y, core::f32::consts::FRAC_PI_2),
    )
}

#[test]
fn contains_point_follows_the_rotation() {
    let oriented_box = turned();
    assert!(oriented_box.contains_point(Vector3::new(0.0, 0.0, 11.5)));
    assert!(oriented_box.contains_point(Vector3::new(0.4, 0.4, 8.5)));
    assert!(!oriented_box.contains_point(Vector3::new(1.5, 0.0, 10.0)));
    assert!(!oriented_box.contains_point(Vector3::new(0.0, 0.6, 10.0)));
    assert!(!oriented_box.contains_point(Vector3::new(0.0, 0.0, 12.5)));
}

#[test]
fn closest_point_clamps_in_the_box_frame() {
    let oriented_box = turned();
    let outside = oriented_box.closest_point(Vector3::new(3.0, 0.0, 14.0));
    assert!(
        outside
            .to_glam()
            .abs_diff_eq(Vector3::new(0.5, 0.0, 12.0).to_glam(), 1e-5),
        "{outside:?}"
    );
    let inside = Vector3::new(0.1, -0.2, 9.0);
    assert!(
        oriented_box
            .closest_point(inside)
            .to_glam()
            .abs_diff_eq(inside.to_glam(), 1e-5)
    );
}

#[test]
fn corners_span_every_sign_combination() {
    let axis_aligned = OrientedBox::new(
        Vector3::new(1.0, 2.0, 3.0),
        Vector3::new(1.0, 2.0, 3.0),
        Quaternion::IDENTITY,
    );
    let corners = axis_aligned.corners();
    assert_eq!(corners[0], Vector3::ZERO);
    assert_eq!(corners[1], Vector3::new(2.0, 0.0, 0.0));
    assert_eq!(corners[2], Vector3::new(0.0, 4.0, 0.0));
    assert_eq!(corners[4], Vector3::new(0.0, 0.0, 6.0));
    assert_eq!(corners[7], Vector3::new(2.0, 4.0, 6.0));
    for (index, corner) in turned().corners().into_iter().enumerate() {
        assert!((corner.z - 10.0).abs() > 1.9, "corner {index} {corner:?}");
        assert!((corner.x.abs() - 0.5).abs() < 1e-5, "corner {index} {corner:?}");
    }
}
