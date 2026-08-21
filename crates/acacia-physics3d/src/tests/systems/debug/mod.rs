use super::*;

#[test]
fn body_color_dynamic() {
    assert_eq!(body_color(BodyType3D::Dynamic, false), COLOR_DYNAMIC);
}

#[test]
fn body_color_kinematic() {
    assert_eq!(body_color(BodyType3D::Kinematic, false), COLOR_KINEMATIC);
}

#[test]
fn body_color_static() {
    assert_eq!(body_color(BodyType3D::Static, false), COLOR_STATIC);
}

#[test]
fn body_color_trigger_overrides_body_type() {
    assert_eq!(body_color(BodyType3D::Dynamic, true), COLOR_TRIGGER);
    assert_eq!(body_color(BodyType3D::Static, true), COLOR_TRIGGER);
}
