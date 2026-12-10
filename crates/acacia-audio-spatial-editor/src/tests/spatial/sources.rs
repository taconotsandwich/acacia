use std::f32::consts::FRAC_PI_2;

use acacia_editor_protocol::viewport::ToolShape;
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec3};

use super::{at, double, fields, handle, near, ray_through};
use crate::spatial::{
    fields::Fields,
    geometry::{Pose, Ray},
    gizmo,
    handle::{FieldValue, pick},
    source::{self, LISTENER, SOURCE},
};

fn scalar(value: Option<FieldValue>) -> f32 {
    match value {
        Some(FieldValue::Scalar(value)) => value,
        other => panic!("not a scalar: {other:?}"),
    }
}

fn audio_source(cone: bool) -> Fields {
    fields([
        ("MinDistance", double(2.0)),
        ("MaxDistance", double(10.0)),
        ("ConeEnabled", PropertyValue::bool(cone)),
        ("ConeInnerAngle", double(60.0)),
        ("ConeOuterAngle", double(120.0)),
    ])
}

#[test]
fn a_source_draws_its_distances_and_offers_them_as_handles() {
    let center = Vec3::new(1.0, 2.0, 3.0);
    let gizmo = source::source(&audio_source(false), at(center));
    assert_eq!(gizmo.handles.len(), 2, "a closed cone offers no handles");
    assert!(matches!(
        gizmo.shapes.as_slice(),
        [
            ToolShape::WireSphere { center: c1, radius: r1, .. },
            ToolShape::WireSphere { center: c2, radius: r2, .. },
        ] if near(Vec3::from_array(*c1), center)
            && (*r1 - 2.0).abs() < 1e-3
            && near(Vec3::from_array(*c2), center)
            && (*r2 - 10.0).abs() < 1e-3
    ));
    assert!(near(handle(&gizmo, "MinDistance").at, center + Vec3::X * 2.0));
    assert!(near(handle(&gizmo, "MaxDistance").at, center + Vec3::X * 10.0));
}

#[test]
fn a_distance_stays_between_its_bounds() {
    let gizmo = source::source(&audio_source(false), at(Vec3::ZERO));
    let min = handle(&gizmo, "MinDistance");
    let max = handle(&gizmo, "MaxDistance");
    assert_eq!(scalar(min.value(ray_through(Vec3::X * 5.0))), 5.0);
    assert_eq!(scalar(min.value(ray_through(Vec3::X * 50.0))), 10.0);
    assert_eq!(scalar(min.value(ray_through(Vec3::X * -5.0))), 0.01);
    assert_eq!(scalar(max.value(ray_through(Vec3::X * 15.0))), 15.0);
    assert_eq!(scalar(max.value(ray_through(Vec3::X))), 2.0);
}

#[test]
fn crossed_authored_distances_do_not_stop_a_drag() {
    let crossed = fields([("MinDistance", double(50.0)), ("MaxDistance", double(5.0))]);
    let gizmo = source::source(&crossed, at(Vec3::ZERO));
    let min = handle(&gizmo, "MinDistance");
    assert_eq!(scalar(min.value(ray_through(Vec3::X * 30.0))), 5.0);
}

#[test]
fn a_cone_handle_gives_the_full_angle_around_forward() {
    let gizmo = source::source(&audio_source(true), at(Vec3::ZERO));
    let inner = handle(&gizmo, "ConeInnerAngle");
    let outer = handle(&gizmo, "ConeOuterAngle");
    let half = 30f32.to_radians();
    assert!(near(inner.at, Vec3::new(half.sin(), 0.0, half.cos()) * 10.0));
    // A ray down +Y reaches the handle's plane, the source's XZ.
    let through = |x: f32, z: f32| Ray::new([x, -20.0, z], [0.0, 1.0, 0.0]).expect("the ray has a direction");
    assert!((scalar(inner.value(through(1.0, 1.0))) - 90.0).abs() < 1e-3);
    assert_eq!(
        scalar(inner.value(through(1.0, -1.0))),
        120.0,
        "the outer angle bounds the inner"
    );
    assert!((scalar(outer.value(through(1.0, -1.0))) - 270.0).abs() < 1e-3);
    assert_eq!(
        scalar(outer.value(through(0.0, 1.0))),
        60.0,
        "the inner angle bounds the outer"
    );
}

#[test]
fn a_turned_source_draws_and_drags_along_its_own_axes() {
    let pose = Pose::from_tr(Vec3::new(0.0, 0.0, 4.0), Quat::from_rotation_y(FRAC_PI_2));
    let gizmo = source::source(&audio_source(true), pose);
    // The node's X turns to world -Z, and its Z, the cone's forward, to +X.
    let max = handle(&gizmo, "MaxDistance");
    assert!(near(max.at, Vec3::new(0.0, 0.0, -6.0)));
    let along = Ray::new([20.0, 0.0, -11.0], [-1.0, 0.0, 0.0]).unwrap();
    assert!((scalar(max.value(along)) - 15.0).abs() < 1e-3);
    let half = 60f32.to_radians();
    assert!(near(
        handle(&gizmo, "ConeOuterAngle").at,
        pose.position + Vec3::new(half.cos(), 0.0, -half.sin()) * 10.0
    ));
}

#[test]
fn a_preview_moves_the_gizmo_without_a_write() {
    let previewed = audio_source(false).with("MaxDistance", FieldValue::Scalar(15.0));
    let gizmo = source::source(&previewed, at(Vec3::ZERO));
    assert!(near(handle(&gizmo, "MaxDistance").at, Vec3::X * 15.0));
    let ray = ray_through(Vec3::X * 15.0);
    assert_eq!(pick(&gizmo.handles, ray).unwrap().path, "MaxDistance");
}

#[test]
fn a_listener_draws_forward_and_up_and_offers_no_handle() {
    let pose = Pose::from_tr(Vec3::X, Quat::from_rotation_y(FRAC_PI_2));
    let gizmo = gizmo::of(LISTENER, &Fields::default(), pose).unwrap();
    assert!(gizmo.handles.is_empty());
    assert_eq!(gizmo.shapes.len(), 2);
    assert!(
        matches!(gizmo.shapes[0], ToolShape::Line { to, .. } if near(Vec3::from_array(to), Vec3::X * 2.0)),
        "forward"
    );
    assert!(
        matches!(gizmo.shapes[1], ToolShape::Line { to, .. } if near(Vec3::from_array(to), Vec3::new(1.0, 1.0, 0.0))),
        "up"
    );
    assert!(gizmo::of(SOURCE, &audio_source(true), pose).is_some());
}

#[test]
fn a_source_draws_its_near_and_far_distances_in_the_theme_info_color() {
    let gizmo = source::source(&audio_source(false), at(Vec3::ZERO));
    let colors: Vec<[f32; 4]> = gizmo
        .shapes
        .iter()
        .filter_map(|shape| match shape {
            ToolShape::WireSphere { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    let info = [94.0 / 255.0, 177.0 / 255.0, 1.0];
    assert_eq!(
        colors,
        [[info[0], info[1], info[2], 0.9], [info[0], info[1], info[2], 0.45]]
    );
}

#[test]
fn every_2d_and_3d_source_is_marked_with_the_audio_icon() {
    use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};

    crate::initialize_editor_registry();
    let icons = acacia_editor_protocol::editor_registry().entries::<GizmoIconComponent>();
    let audio: Vec<&str> = icons
        .iter()
        .filter(|icon| icon.kind == GizmoKind::Audio)
        .map(|icon| icon.component)
        .collect();
    assert_eq!(audio, [SOURCE, source::SOURCE_2D]);
    assert!(
        icons.iter().all(|icon| icon.component != LISTENER),
        "a listener draws its own axes and takes no icon"
    );
}
