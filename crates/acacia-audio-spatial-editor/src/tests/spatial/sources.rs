use std::f32::consts::{FRAC_PI_2, FRAC_PI_3};

use acacia_editor_protocol::viewport::{ToolHandleKind, ToolShape};
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec2, Vec3};

use super::{at, double, fields, handle, near, pos3};
use crate::spatial::{
    fields::Fields,
    geometry::{Pose, Pose2D, WorldPose},
    gizmo,
    handle::FieldValue,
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
        ("ConeInnerAngle", double(f64::from(FRAC_PI_3))),
        ("ConeOuterAngle", double(f64::from(2.0 * FRAC_PI_3))),
    ])
}

#[test]
fn a_source_offers_its_distances_as_handles_and_leaves_its_ranges_to_the_guide() {
    let center = Vec3::new(1.0, 2.0, 3.0);
    let gizmo = source::source(&audio_source(true), at(center));
    assert_eq!(gizmo.handles.len(), 4);
    assert!(gizmo.shapes.is_empty(), "the World View guide draws the ranges");
    assert_eq!(
        source::source(&audio_source(false), at(center)).handles.len(),
        2,
        "a closed cone offers no handles"
    );
    assert!(near(handle(&gizmo, "MinDistance").at, center + Vec3::X * 2.0));
    assert!(near(handle(&gizmo, "MaxDistance").at, center + Vec3::X * 10.0));
    assert!(matches!(
        handle(&gizmo, "MaxDistance")
            .to_tool_handle(1, WorldPose::ThreeD(at(center)))
            .spec,
        ToolHandleKind::AxisSlider { .. }
    ));
}

#[test]
fn a_2d_source_offers_its_distances_and_cone_as_handles_and_leaves_its_ranges_to_the_guide() {
    let pose = Pose2D::from_tr(Vec2::new(1.0, 2.0), 0.0);
    let gizmo = source::source_2d(&audio_source(true), pose);
    assert!(gizmo.shapes.is_empty(), "the World View guide draws the ranges");
    assert!(near(handle(&gizmo, "MaxDistance").at, Vec3::new(11.0, 2.0, 0.0)));
    assert!(matches!(
        handle(&gizmo, "MaxDistance")
            .to_tool_handle(1, WorldPose::TwoD(pose))
            .spec,
        ToolHandleKind::FreeMove2D { .. }
    ));
    // The cone opens around the node's Y; its rim handle sits on the X side.
    let half = 30f32.to_radians();
    assert!(near(
        handle(&gizmo, "ConeInnerAngle").at,
        Vec3::new(1.0 + half.sin() * 10.0, 2.0 + half.cos() * 10.0, 0.0)
    ));
}

#[test]
fn a_distance_stays_between_its_bounds() {
    let gizmo = source::source(&audio_source(false), at(Vec3::ZERO));
    let min = handle(&gizmo, "MinDistance");
    let max = handle(&gizmo, "MaxDistance");
    assert_eq!(scalar(min.evaluate(pos3(Vec3::X * 5.0))), 5.0);
    assert_eq!(scalar(min.evaluate(pos3(Vec3::X * 50.0))), 10.0);
    assert_eq!(scalar(min.evaluate(pos3(Vec3::X * -5.0))), 0.01);
    assert_eq!(scalar(max.evaluate(pos3(Vec3::X * 15.0))), 15.0);
    assert_eq!(scalar(max.evaluate(pos3(Vec3::X))), 2.0);
}

#[test]
fn crossed_authored_distances_do_not_stop_a_drag() {
    let crossed = fields([("MinDistance", double(50.0)), ("MaxDistance", double(5.0))]);
    let gizmo = source::source(&crossed, at(Vec3::ZERO));
    let min = handle(&gizmo, "MinDistance");
    assert_eq!(scalar(min.evaluate(pos3(Vec3::X * 30.0))), 5.0);
}

#[test]
fn a_cone_handle_gives_the_full_angle_around_forward() {
    let gizmo = source::source(&audio_source(true), at(Vec3::ZERO));
    let inner = handle(&gizmo, "ConeInnerAngle");
    let outer = handle(&gizmo, "ConeOuterAngle");
    let half = 30f32.to_radians();
    assert!(near(inner.at, Vec3::new(half.sin(), 0.0, half.cos()) * 10.0));
    assert!((scalar(inner.evaluate(pos3(Vec3::new(1.0, 0.0, 1.0)))) - FRAC_PI_2).abs() < 1e-5);
    assert_eq!(
        scalar(inner.evaluate(pos3(Vec3::new(1.0, 0.0, -1.0)))),
        2.0 * FRAC_PI_3,
        "the outer angle bounds the inner"
    );
    assert!((scalar(outer.evaluate(pos3(Vec3::new(1.0, 0.0, -1.0)))) - 3.0 * FRAC_PI_2).abs() < 1e-5);
    assert_eq!(
        scalar(outer.evaluate(pos3(Vec3::new(0.0, 0.0, 1.0)))),
        FRAC_PI_3,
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
    assert!((scalar(max.evaluate(pos3(Vec3::new(0.0, 0.0, -11.0)))) - 15.0).abs() < 1e-3);
    let half = 60f32.to_radians();
    assert!(near(
        handle(&gizmo, "ConeOuterAngle").at,
        pose.position + Vec3::new(half.cos(), 0.0, -half.sin()) * 10.0
    ));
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
