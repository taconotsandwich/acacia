use core::mem::size_of;

use acacia_core::{AssetId, Color, Frustum, NodePose2D, NodePose3D, Plane};
use glam::camera::rh::proj::directx::orthographic;
use glam::{Quat, Vec2, Vec3};

use crate::{
    GizmoAsset2D, GizmoAsset3D, GizmoCap, GizmoConfigStore, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle,
    GizmoMarker, GizmoMarkerShape, GizmoPrimitiveBatch, GizmoSegment, GizmoStyle, GizmoTriangle, Gizmos2D, Gizmos3D,
    pack_style_flags, unpack_cap, unpack_depth_mode_tag, unpack_is_2d, unpack_join, unpack_line_style,
    unpack_occluded_alpha,
};

#[test]
fn pod_gpu_record_sizes_match_shader_layout() {
    assert_eq!(size_of::<GizmoSegment>(), 64);
    assert_eq!(size_of::<GizmoTriangle>(), 80);
    assert_eq!(size_of::<GizmoMarker>(), 48);
}

#[test]
fn style_flags_pack_and_unpack_roundtrip() {
    let style = GizmoStyle::default()
        .with_depth_mode(GizmoDepthMode::Occluded(0.35))
        .with_line_style(GizmoLineStyle::Dashed)
        .with_cap(GizmoCap::Diamond)
        .with_join(GizmoLineJoin::Round);

    let flags = pack_style_flags(style, true);
    assert_eq!(unpack_depth_mode_tag(flags), 1);
    assert_eq!(unpack_line_style(flags), GizmoLineStyle::Dashed);
    assert_eq!(unpack_cap(flags), GizmoCap::Diamond);
    assert_eq!(unpack_join(flags), GizmoLineJoin::Round);
    assert!(unpack_is_2d(flags));
    assert!((unpack_occluded_alpha(flags) - 0.35).abs() < 0.01);
}

#[test]
fn gizmos_raii_scopes_restore_style_and_matrix() {
    let mut g = Gizmos3D::new();
    {
        let mut g = g.with_line_width(4.0);
        let mut g = g.with_pose(NodePose3D::new(Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY, Vec3::ONE));
        g.line(Vec3::ZERO, Vec3::X, Color::RED);
    }
    g.line(Vec3::ZERO, Vec3::Y, Color::GREEN);

    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut out);
    assert_eq!(out.segments.len(), 2);
    assert!((out.segments[0].a[0] - 10.0).abs() < 1e-5);
    assert!((out.segments[0].b[0] - 11.0).abs() < 1e-5);
    assert!((out.segments[0].width_px - 4.0).abs() < 1e-5);
    assert!((out.segments[1].a[0]).abs() < 1e-5);
    assert!((out.segments[1].b[1] - 1.0).abs() < 1e-5);
    assert!((out.segments[1].width_px - 1.5).abs() < 1e-5);
}

#[test]
fn timed_gizmos_survive_frame_clear_until_expiry() {
    let mut g = Gizmos3D::new();
    g.line(Vec3::ZERO, Vec3::X, Color::WHITE);
    {
        let mut g = g.with_duration(1.0);
        g.line(Vec3::ZERO, Vec3::Y, Color::RED);
    }
    assert_eq!(g.segment_count(), 2);
    g.tick_and_clear_immediate(0.6);
    assert_eq!(g.timed_bucket_count(), 1);
    assert_eq!(g.segment_count(), 1);
    g.tick_and_clear_immediate(0.5);
    assert_eq!(g.timed_bucket_count(), 0);
    assert_eq!(g.segment_count(), 0);
}

#[test]
fn group_config_filters_and_scales_primitives() {
    let mut g = Gizmos2D::new();
    {
        let mut g = g.with_group(GizmoGroup::PHYSICS);
        g.circle(Vec2::ZERO, 2.0, Color::GREEN);
    }
    {
        let mut g = g.with_group(GizmoGroup::AUDIO);
        g.circle_filled(Vec2::ZERO, 1.0, Color::CYAN);
    }

    let mut cfg = GizmoConfigStore::new();
    cfg.set_group_enabled(GizmoGroup::PHYSICS, false);
    cfg.group_mut(GizmoGroup::AUDIO).opacity = 0.5;
    cfg.group_mut(GizmoGroup::AUDIO).depth_override = Some(GizmoDepthMode::Overlay);

    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&cfg, &mut out);
    assert!(out.segments.is_empty(), "physics group should be hidden");
    assert!(!out.triangles.is_empty());
    assert!((out.triangles[0].color[3] - 0.5).abs() < 1e-4);
    assert_eq!(unpack_depth_mode_tag(out.triangles[0].style_flags), 2);
}

#[test]
fn retained_assets_stamp_with_pose_and_cover_primitives() {
    let mut asset3 = GizmoAsset3D::new();
    asset3.wire_box(Vec3::ZERO, Vec3::splat(2.0), Color::YELLOW);
    assert_eq!(asset3.batch.segments.len(), 12);

    let mut g3 = Gizmos3D::new();
    g3.asset(
        NodePose3D::new(Vec3::new(0.0, 5.0, 0.0), Quat::IDENTITY, Vec3::ONE),
        &asset3,
    );
    g3.wire_sphere(Vec3::ZERO, 1.0, Color::RED);
    g3.sphere_filled(Vec3::ZERO, 0.5, Color::BLUE);
    g3.capsule(NodePose3D::IDENTITY, 0.5, 1.0, Color::WHITE);
    g3.cylinder(NodePose3D::IDENTITY, 0.5, 1.0, Color::WHITE);
    g3.cone(Vec3::ZERO, Vec3::Y, 2.0, 0.6, Color::CYAN);
    let frustum = Frustum::from_view_proj(orthographic(-2.0, 2.0, -2.0, 2.0, 0.5, 10.0));
    g3.frustum(&frustum, Color::MAGENTA);
    g3.plane(Vec3::ZERO, Vec3::Y, 2.0, Color::WHITE);
    g3.grid(Vec3::ZERO, Vec3::Y, Vec2::ONE, [4, 4], Color::WHITE);
    g3.axes(NodePose3D::IDENTITY, 1.0);
    g3.bezier(Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Y, Vec3::Z, 8, Color::WHITE);
    g3.marker(Vec3::ZERO, 12.0, GizmoMarkerShape::Diamond, Color::RED);
    g3.icon(Vec3::Y, AssetId::from_stable_name("test://icon"), 24.0, Color::WHITE);
    g3.label(Vec3::Y, "probe", Color::WHITE);
    assert!(g3.segment_count() > 50);
    assert!(g3.triangle_count() > 100);
    assert_eq!(g3.marker_count(), 1);

    let mut asset2 = GizmoAsset2D::new();
    asset2.rect(Vec2::ZERO, Vec2::splat(2.0), 0.0, Color::GREEN);
    let mut g2 = Gizmos2D::new();
    g2.asset(NodePose2D::new(Vec2::new(3.0, 4.0), 0.0, Vec2::ONE), &asset2);
    g2.annulus(Vec2::ZERO, 1.0, 2.0, 0.0, 1.5, Color::WHITE);
    g2.capsule(Vec2::ZERO, 0.5, 1.0, 0.0, Color::CYAN);
    g2.axes(NodePose2D::IDENTITY, 1.0);
    assert!(g2.segment_count() > 10);
    assert!(g2.triangle_count() > 8);
    let _ = Plane::new(Vec3::Y, 0.0);
}

#[test]
fn asset_style_enabled_flag_pop_underflow_and_line_style_behave_accurately() {
    let mut asset = GizmoAsset2D::new();
    asset.set_style(GizmoStyle::default().with_line_width(7.0));
    asset.line(Vec2::ZERO, Vec2::X, Color::WHITE);
    assert_eq!(asset.batch.segments.len(), 1);
    assert_eq!(asset.batch.segments[0].width_px, 7.0);

    let mut g2 = Gizmos2D::new();
    assert!(g2.is_enabled());
    g2.set_enabled(false);
    assert!(!g2.is_enabled());
    assert!(!g2.pop_style());

    let mut g3 = Gizmos3D::new();
    assert!(!g3.pop_style());
    g3.cross(Vec3::ZERO, 2.0, Color::WHITE);
    assert_eq!(g3.segment_count(), 3);
}

#[test]
fn tessellation_preserves_arc_lengths_caps_offsets_and_shapes() {
    let mut g3 = Gizmos3D::new();
    {
        let mut s = g3.with_line_style(GizmoLineStyle::Dashed);
        let mut s = s.with_line_width(4.0);
        s.polyline(&[Vec3::ZERO, Vec3::X * 2.0, Vec3::X * 5.0], false, Color::WHITE);
    }
    let mut cfg = GizmoConfigStore::new();
    cfg.global_line_width_scale = 2.0;
    let mut out = GizmoPrimitiveBatch::default();
    g3.collect_into(&cfg, &mut out);
    assert_eq!(out.segments.len(), 2);
    assert_eq!(unpack_line_style(out.segments[0].style_flags), GizmoLineStyle::Dashed);
    assert_eq!(out.segments[0].width_px, 8.0);
    assert!((out.segments[0].a[3] - 0.0).abs() < 1e-5);
    assert!((out.segments[0].b[3] - 2.0).abs() < 1e-5);
    assert!((out.segments[1].a[3] - 2.0).abs() < 1e-5);
    assert!((out.segments[1].b[3] - 5.0).abs() < 1e-5);

    let mut tick_gizmos = Gizmos3D::new();
    {
        let mut s = tick_gizmos.with_cap(GizmoCap::Tick);
        s.line(Vec3::ZERO, Vec3::X * 2.0, Color::WHITE);
    }
    let mut tick_out = GizmoPrimitiveBatch::default();
    tick_gizmos.collect_into(&GizmoConfigStore::new(), &mut tick_out);
    assert_eq!(tick_out.segments.len(), 2);
    let tick_len =
        Vec3::from_slice(&tick_out.segments[1].a[..3]).distance(Vec3::from_slice(&tick_out.segments[1].b[..3]));
    assert!(tick_len > 0.1);

    let mut arc_gizmos = Gizmos3D::new();
    arc_gizmos.arc(Vec3::ZERO, Vec3::Y, Vec3::X, 1.0, core::f32::consts::PI, Color::WHITE);
    assert!(arc_gizmos.segment_count() > 4);

    let mut ann_gizmos = Gizmos2D::new();
    ann_gizmos.annulus(Vec2::new(5.0, 7.0), 1.0, 2.0, 0.0, 1.5, Color::WHITE);
    let mut ann_out = GizmoPrimitiveBatch::default();
    ann_gizmos.collect_into(&GizmoConfigStore::new(), &mut ann_out);
    assert!(!ann_out.triangles.is_empty());
    assert!((ann_out.triangles[0].p1[1] - 7.0).abs() < 1e-4);

    let mut cyl_gizmos = Gizmos3D::new();
    cyl_gizmos.cylinder(NodePose3D::IDENTITY, 1.0, 2.0, Color::WHITE);
    assert!(cyl_gizmos.segment_count() >= 12);

    let mut bez_gizmos = Gizmos3D::new();
    bez_gizmos.bezier(Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(10.0, 0.0, 0.0), 4, Color::WHITE);
    let mut bez_out = GizmoPrimitiveBatch::default();
    bez_gizmos.collect_into(&GizmoConfigStore::new(), &mut bez_out);
    assert!((bez_out.segments.last().unwrap().b[0] - 10.0).abs() < 1e-4);

    let mut grid_gizmos = Gizmos3D::new();
    grid_gizmos.grid(Vec3::new(10.0, 20.0, 30.0), Vec3::Y, Vec2::ONE, [2, 2], Color::WHITE);
    let mut grid_out = GizmoPrimitiveBatch::default();
    grid_gizmos.collect_into(&GizmoConfigStore::new(), &mut grid_out);
    assert_eq!(grid_out.segments.len(), 6);
    for seg in &grid_out.segments {
        assert!(seg.b[0] >= 8.9 && seg.b[0] <= 11.1);
        assert!((seg.b[1] - 20.0).abs() < 1e-4);
        assert!(seg.b[2] >= 28.9 && seg.b[2] <= 31.1);
    }
}
