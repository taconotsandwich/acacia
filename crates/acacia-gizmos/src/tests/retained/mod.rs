use acacia_app::RenderLayerMask;
use acacia_core::engine::ToScript;
use acacia_core::{Color, NodePose3D, Quaternion, Vector2, Vector3};
use glam::{Mat4, Vec2, Vec3};

use crate::{
    GizmoCodecError, GizmoCommandDecoder, GizmoCommandEncoder, GizmoDepthMode, GizmoGroup, GizmoRenderer2D,
    GizmoRenderer3D, GizmoStyle, Gizmos2D, Gizmos3D, RetainedGizmo3D, unpack_depth_mode_tag,
};

fn recorded_style() -> GizmoStyle {
    GizmoStyle::default()
        .with_line_width(7.0)
        .with_depth_mode(GizmoDepthMode::Overlay)
        .with_layer_mask(RenderLayerMask::new(2))
}

fn stamp_style() -> GizmoStyle {
    GizmoStyle::default()
        .with_color(Color::new(0.5, 0.5, 0.5, 1.0))
        .with_line_width(1.0)
        .with_group(GizmoGroup::PHYSICS)
        .with_layer_mask(RenderLayerMask::new(8))
}

#[test]
fn a_stamp_keeps_the_recorded_style_and_sets_tint_group_and_layers() {
    let mut recorded = RetainedGizmo3D::new();
    recorded
        .with_style(recorded_style())
        .line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);

    let mut gizmos = Gizmos3D::new();
    gizmos.with_style(stamp_style()).stamp(
        NodePose3D::new(Vector3::new(0.0, 5.0, 0.0), Quaternion::IDENTITY, Vector3::ONE),
        &recorded,
    );

    let batch = gizmos.recorder.batch_for_test(GizmoGroup::PHYSICS);
    let [segment] = batch.segments.as_slice() else {
        panic!("one segment, got {:?}", batch.segments);
    };
    assert_eq!(segment.a[..3], [0.0, 5.0, 0.0]);
    assert_eq!(segment.b[..3], [1.0, 5.0, 0.0]);
    assert_eq!(segment.width_px, 7.0);
    assert_eq!(unpack_depth_mode_tag(segment.style_flags), 2);
    assert_eq!(segment.layer_mask, 8);
    assert_eq!(segment.color, Color::new(0.5, 0.0, 0.0, 1.0).to_linear().to_array());
}

#[test]
fn a_stamp_in_a_stream_draws_what_a_stamp_call_draws() {
    let mut recorded = RetainedGizmo3D::new();
    recorded
        .with_style(recorded_style())
        .line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
    let pose = NodePose3D::new(Vector3::new(0.0, 5.0, 0.0), Quaternion::IDENTITY, Vector3::ONE);
    let mut expected = Gizmos3D::new();
    expected.with_style(stamp_style()).stamp(pose, &recorded);

    let mut body = GizmoCommandEncoder::new(false);
    body.push_style(recorded_style());
    body.line_3d(Vec3::ZERO, Vec3::X, Color::RED);
    body.pop_style();
    let mut stream = GizmoCommandEncoder::new(false);
    stream.push_style(stamp_style());
    stream.stamp(Mat4::from_translation(Vec3::new(0.0, 5.0, 0.0)), &body);
    stream.pop_style();
    let mut decoded = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(stream.as_bytes(), &mut decoded).expect("the stream decodes");

    assert_eq!(
        decoded.recorder.batch_for_test(GizmoGroup::PHYSICS),
        expected.recorder.batch_for_test(GizmoGroup::PHYSICS)
    );
}

#[test]
fn a_recording_decodes_into_a_retained_gizmo_and_refuses_a_stamp_inside_it() {
    let mut body = GizmoCommandEncoder::new(false);
    body.line_3d(Vec3::ZERO, Vec3::X, Color::RED);
    let mut expected = RetainedGizmo3D::new();
    expected.line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
    assert_eq!(
        GizmoCommandDecoder::decode_retained_3d(body.as_bytes()).map(|gizmo| gizmo.batch),
        Ok(expected.batch)
    );
    assert!(matches!(
        GizmoCommandDecoder::decode_retained_2d(body.as_bytes()),
        Err(GizmoCodecError::DimensionMismatch { .. })
    ));

    let mut nested = GizmoCommandEncoder::new(false);
    nested.stamp(Mat4::IDENTITY, &body);
    assert_eq!(
        GizmoCommandDecoder::decode_retained_3d(nested.as_bytes()).err(),
        Some(GizmoCodecError::NestedStamp)
    );
}

#[test]
fn a_renderer_is_saved_without_its_gizmo() {
    use acacia_node::NodeComponent;
    let renderer = GizmoRenderer3D::default()
        .with_tint(Color::new(0.25, 0.5, 0.75, 1.0))
        .with_group(GizmoGroup::AUDIO)
        .with_layer_mask(RenderLayerMask::new(4));
    let value = renderer.encode_component();
    assert_eq!(GizmoRenderer3D::decode_component(&value).expect("decodes"), renderer);

    let mut drawn = RetainedGizmo3D::new();
    drawn.line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
    let drawing = GizmoRenderer3D::default().with_gizmo(drawn);
    let reloaded = GizmoRenderer3D::decode_component(&drawing.encode_component()).expect("decodes");
    assert!(reloaded.gizmo().is_empty());
    assert_eq!(GizmoRenderer2D::default().layer_mask(), RenderLayerMask::ALL);
}

#[test]
fn a_shape_with_a_bad_size_or_value_draws_nothing_and_keeps_the_others() {
    let mut gizmos = Gizmos3D::new();
    gizmos.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
    gizmos.line(Vector3::new(f32::NAN, 0.0, 0.0), Vector3::UNIT_X, Color::WHITE);
    gizmos.wire_sphere(Vector3::ZERO, f32::INFINITY, Color::WHITE);
    gizmos.wire_box(NodePose3D::IDENTITY, Vector3::new(1.0, -1.0, 1.0), Color::WHITE);
    gizmos.capsule(NodePose3D::IDENTITY, -0.5, 1.0, Color::WHITE);
    gizmos.cylinder(NodePose3D::IDENTITY, 0.5, -1.0, Color::WHITE);
    gizmos.cross(Vector3::ZERO, -1.0, Color::WHITE);
    gizmos.plane(Vector3::ZERO, Vector3::UNIT_Y, -1.0, Color::WHITE);
    gizmos.axes(NodePose3D::IDENTITY, -1.0);
    gizmos.grid(
        Vector3::ZERO,
        Vector3::UNIT_Y,
        Vector2::new(1.0, -1.0),
        2,
        2,
        Color::WHITE,
    );
    gizmos.marker(Vector3::ZERO, 0.0, crate::GizmoMarkerShape::Diamond, Color::WHITE);
    gizmos.label(Vector3::ZERO, "none", Color::WHITE, 0.0);
    assert_eq!(gizmos.recorder.total_segments(), 1);
    assert_eq!(gizmos.recorder.total_triangles(), 0);
    assert_eq!(gizmos.recorder.total_markers(), 0);

    let mut flat = Gizmos2D::new();
    flat.rect(Vector2::ZERO, Vector2::new(-1.0, 1.0), 0.0, Color::WHITE);
    flat.annulus(Vector2::ZERO, -1.0, 2.0, 0.0, 1.0, Color::WHITE);
    flat.capsule(Vector2::ZERO, 1.0, -1.0, 0.0, Color::WHITE);
    flat.line(
        Vec2::new(0.0, f32::NEG_INFINITY).to_script(),
        Vector2::ZERO,
        Color::WHITE,
    );
    assert!(flat.recorder.is_empty());
}

#[test]
fn a_mirrored_pose_still_draws_a_box() {
    let mirrored = NodePose3D::new(Vector3::ZERO, Quaternion::IDENTITY, Vector3::new(-1.0, 1.0, 1.0));
    let mut gizmos = Gizmos3D::new();
    gizmos.wire_box(mirrored, Vector3::splat(2.0), Color::WHITE);
    assert_eq!(gizmos.recorder.total_segments(), 12);
    let mut retained = RetainedGizmo3D::new();
    retained.wire_box(mirrored, Vector3::splat(2.0), Color::WHITE);
    assert_eq!(retained.batch.segments.len(), 12);
}
