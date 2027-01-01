use core::mem::size_of;

use acacia_core::engine::{TextureRefParts, ToScript, script_slice, texture_ref_from_parts};
use acacia_core::{AssetId, Color, Frustum, NodePose2D, NodePose3D, Plane, Quaternion, TextureRef, Vector2, Vector3};
use glam::camera::rh::proj::directx::orthographic;
use glam::{Quat, Vec2, Vec3};

use crate::{
    GizmoBatchTransform, GizmoCap, GizmoConfigStore, GizmoDepthMode, GizmoGroup, GizmoGroupConfig, GizmoLineJoin,
    GizmoLineStyle, GizmoMarker, GizmoMarkerShape, GizmoPrimitiveBatch, GizmoScope2D, GizmoScope3D, GizmoSegment,
    GizmoStyle, GizmoTriangle, Gizmos2D, Gizmos3D, RetainedGizmo2D, RetainedGizmo3D, pack_style_flags, unpack_cap,
    unpack_depth_mode_tag, unpack_is_2d, unpack_join, unpack_line_style, unpack_occluded_alpha,
};

fn icon_texture(name: &str) -> TextureRef {
    texture_ref_from_parts(TextureRefParts::Texture(AssetId::from_stable_name(name)))
}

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
        let mut g = g.with_pose(NodePose3D::new(
            Vector3::new(10.0, 0.0, 0.0),
            Quaternion::IDENTITY,
            Vector3::ONE,
        ));
        g.line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
    }
    g.line(Vector3::ZERO, Vector3::UNIT_Y, Color::GREEN);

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
    g.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
    {
        let mut g = g.with_duration(1.0);
        g.line(Vector3::ZERO, Vector3::UNIT_Y, Color::RED);
    }
    assert_eq!(g.recorder.total_segments(), 2);
    g.tick_and_clear_immediate(0.6);
    assert_eq!(g.recorder.timed_count(), 1);
    assert_eq!(g.recorder.total_segments(), 1);
    g.tick_and_clear_immediate(0.5);
    assert_eq!(g.recorder.timed_count(), 0);
    assert_eq!(g.recorder.total_segments(), 0);
}

#[test]
fn group_config_filters_and_scales_primitives() {
    let mut g = Gizmos2D::new();
    {
        let mut g = g.with_group(GizmoGroup::PHYSICS);
        g.circle(Vector2::ZERO, 2.0, Color::GREEN);
    }
    {
        let mut g = g.with_group(GizmoGroup::AUDIO);
        g.circle_filled(Vector2::ZERO, 1.0, Color::CYAN);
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
fn retained_gizmos_stamp_with_pose_and_cover_primitives() {
    let mut gizmo3 = RetainedGizmo3D::new();
    gizmo3.wire_box(NodePose3D::IDENTITY, Vector3::splat(2.0), Color::YELLOW);
    assert_eq!(gizmo3.batch.segments.len(), 12);

    let mut g3 = Gizmos3D::new();
    g3.stamp(
        NodePose3D::new(Vector3::new(0.0, 5.0, 0.0), Quaternion::IDENTITY, Vector3::ONE),
        &gizmo3,
    );
    g3.wire_sphere(Vector3::ZERO, 1.0, Color::RED);
    g3.sphere_filled(Vector3::ZERO, 0.5, Color::BLUE);
    g3.capsule(NodePose3D::IDENTITY, 0.5, 1.0, Color::WHITE);
    g3.cylinder(NodePose3D::IDENTITY, 0.5, 1.0, Color::WHITE);
    g3.cone(Vector3::ZERO, Vector3::UNIT_Y, 2.0, 0.6, Color::CYAN);
    let frustum = Frustum::from_view_proj(orthographic(-2.0, 2.0, -2.0, 2.0, 0.5, 10.0).to_script());
    g3.frustum(&frustum, Color::MAGENTA);
    g3.plane(Vector3::ZERO, Vector3::UNIT_Y, 2.0, Color::WHITE);
    g3.grid(Vector3::ZERO, Vector3::UNIT_Y, Vector2::ONE, 4, 4, Color::WHITE);
    g3.axes(NodePose3D::IDENTITY, 1.0);
    g3.bezier(
        Vector3::ZERO,
        Vector3::UNIT_X,
        (Vec3::X + Vec3::Y).to_script(),
        Vector3::UNIT_Z,
        8,
        Color::WHITE,
    );
    g3.marker(Vector3::ZERO, 12.0, GizmoMarkerShape::Diamond, Color::RED);
    g3.icon(Vector3::UNIT_Y, icon_texture("test://icon"), 24.0, Color::WHITE);
    g3.label(Vector3::UNIT_Y, "probe", Color::WHITE, 12.0);
    assert!(g3.recorder.total_segments() > 50);
    assert!(g3.recorder.total_triangles() > 100);
    assert_eq!(g3.recorder.total_markers(), 1);

    let mut gizmo2 = RetainedGizmo2D::new();
    gizmo2.rect(Vector2::ZERO, Vector2::splat(2.0), 0.0, Color::GREEN);
    let mut g2 = Gizmos2D::new();
    g2.stamp(NodePose2D::new(Vector2::new(3.0, 4.0), 0.0, Vector2::ONE), &gizmo2);
    g2.annulus(Vector2::ZERO, 1.0, 2.0, 0.0, 1.5, Color::WHITE);
    g2.capsule(Vector2::ZERO, 0.5, 1.0, 0.0, Color::CYAN);
    g2.axes(NodePose2D::IDENTITY, 1.0);
    assert!(g2.recorder.total_segments() > 10);
    assert!(g2.recorder.total_triangles() > 8);
    let _ = Plane::new(Vector3::UNIT_Y, 0.0);
}

#[test]
fn retained_style_enabled_flag_pop_underflow_and_line_style_behave_accurately() {
    let mut gizmo = RetainedGizmo2D::new();
    {
        let mut s = gizmo.with_style(GizmoStyle::default().with_line_width(7.0));
        s.line(Vector2::ZERO, Vector2::UNIT_X, Color::WHITE);
    }
    assert_eq!(gizmo.batch.segments.len(), 1);
    assert_eq!(gizmo.batch.segments[0].width_px, 7.0);

    let mut g2 = Gizmos2D::new();
    assert!(!g2.pop_style());

    let mut g3 = Gizmos3D::new();
    assert!(!g3.pop_style());
    g3.cross(Vector3::ZERO, 2.0, Color::WHITE);
    assert_eq!(g3.recorder.total_segments(), 3);
}

#[test]
fn tessellation_preserves_arc_lengths_caps_offsets_and_shapes() {
    let mut g3 = Gizmos3D::new();
    {
        let mut s = g3.with_line_style(GizmoLineStyle::Dashed);
        let mut s = s.with_line_width(4.0);
        s.polyline(
            &[Vector3::ZERO, (Vec3::X * 2.0).to_script(), (Vec3::X * 5.0).to_script()],
            false,
            Color::WHITE,
        );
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
        s.line(Vector3::ZERO, (Vec3::X * 2.0).to_script(), Color::WHITE);
    }
    let mut tick_out = GizmoPrimitiveBatch::default();
    tick_gizmos.collect_into(&GizmoConfigStore::new(), &mut tick_out);
    assert_eq!(tick_out.segments.len(), 2);
    let tick_len =
        Vec3::from_slice(&tick_out.segments[1].a[..3]).distance(Vec3::from_slice(&tick_out.segments[1].b[..3]));
    assert!(tick_len > 0.1);

    let mut arc_gizmos = Gizmos3D::new();
    arc_gizmos.arc(
        Vector3::ZERO,
        Vector3::UNIT_Y,
        Vector3::UNIT_X,
        1.0,
        core::f32::consts::PI,
        Color::WHITE,
    );
    assert!(arc_gizmos.recorder.total_segments() > 4);

    let mut ann_gizmos = Gizmos2D::new();
    ann_gizmos.annulus(Vector2::new(5.0, 7.0), 1.0, 2.0, 0.0, 1.5, Color::WHITE);
    let mut ann_out = GizmoPrimitiveBatch::default();
    ann_gizmos.collect_into(&GizmoConfigStore::new(), &mut ann_out);
    assert!(!ann_out.triangles.is_empty());
    assert!((ann_out.triangles[0].p1[1] - 7.0).abs() < 1e-4);

    let mut cyl_gizmos = Gizmos3D::new();
    cyl_gizmos.cylinder(NodePose3D::IDENTITY, 1.0, 2.0, Color::WHITE);
    assert!(cyl_gizmos.recorder.total_segments() >= 12);

    let mut bez_gizmos = Gizmos3D::new();
    bez_gizmos.bezier(
        Vector3::ZERO,
        Vector3::UNIT_X,
        Vector3::UNIT_Y,
        Vector3::new(10.0, 0.0, 0.0),
        4,
        Color::WHITE,
    );
    let mut bez_out = GizmoPrimitiveBatch::default();
    bez_gizmos.collect_into(&GizmoConfigStore::new(), &mut bez_out);
    assert!((bez_out.segments.last().unwrap().b[0] - 10.0).abs() < 1e-4);

    let mut grid_gizmos = Gizmos3D::new();
    grid_gizmos.grid(
        Vector3::new(10.0, 20.0, 30.0),
        Vector3::UNIT_Y,
        Vector2::ONE,
        2,
        2,
        Color::WHITE,
    );
    let mut grid_out = GizmoPrimitiveBatch::default();
    grid_gizmos.collect_into(&GizmoConfigStore::new(), &mut grid_out);
    assert_eq!(grid_out.segments.len(), 6);
    for seg in &grid_out.segments {
        assert!(seg.b[0] >= 8.9 && seg.b[0] <= 11.1);
        assert!((seg.b[1] - 20.0).abs() < 1e-4);
        assert!(seg.b[2] >= 28.9 && seg.b[2] <= 31.1);
    }
}

#[test]
fn gizmos_2d_is_empty_reflects_every_primitive_and_timed_bucket() {
    let mut g = Gizmos2D::new();
    assert!(g.recorder.is_empty());

    g.line(Vector2::ZERO, Vector2::UNIT_X, Color::WHITE);
    assert!(!g.recorder.is_empty());
    g.clear();
    assert!(g.recorder.is_empty());

    g.triangle(Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y, Color::WHITE);
    assert!(!g.recorder.is_empty());
    g.clear();

    g.marker(Vector2::ZERO, 8.0, GizmoMarkerShape::Dot, Color::WHITE);
    assert!(!g.recorder.is_empty());
    g.clear();

    {
        let mut timed = g.with_duration(1.0);
        timed.icon(Vector2::ZERO, icon_texture("test://timed-icon"), 16.0, Color::WHITE);
    }
    assert!(!g.recorder.is_empty());
    g.clear();
    assert!(g.recorder.is_empty());
}

#[test]
fn gizmos_3d_circle_and_circle_filled_tessellate_in_normal_plane() {
    let center = Vec3::new(1.0, 2.0, 3.0);
    let radius = 1.5;
    let mut g = Gizmos3D::new();
    g.circle(center.to_script(), Vector3::UNIT_Y, radius, Color::CYAN);

    let mut batch = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut batch);
    assert_eq!(batch.segments.len(), 36);
    for seg in &batch.segments {
        let a = Vec3::from_slice(&seg.a[..3]);
        let b = Vec3::from_slice(&seg.b[..3]);
        assert!((a.y - center.y).abs() < 1e-5);
        assert!((b.y - center.y).abs() < 1e-5);
        assert!((a.distance(center) - radius).abs() < 1e-5);
        assert!((b.distance(center) - radius).abs() < 1e-5);
    }

    let mut filled = Gizmos3D::new();
    filled.circle_filled(Vector3::ZERO, Vector3::UNIT_Z, 1.0, Color::RED);
    assert_eq!(filled.recorder.total_triangles(), 24);
}

#[test]
fn unpack_cap_and_depth_mode_decode_all_variants() {
    for cap in [
        GizmoCap::None,
        GizmoCap::Arrow,
        GizmoCap::Dot,
        GizmoCap::Tick,
        GizmoCap::Diamond,
    ] {
        let flags = pack_style_flags(GizmoStyle::default().with_cap(cap), false);
        assert_eq!(unpack_cap(flags), cap);
    }

    assert_eq!(GizmoDepthMode::from_raw(0, 1.0), Some(GizmoDepthMode::DepthTested));
    assert_eq!(GizmoDepthMode::from_raw(1, 0.35), Some(GizmoDepthMode::Occluded(0.35)));
    assert_eq!(GizmoDepthMode::from_raw(1, 2.5), Some(GizmoDepthMode::Occluded(1.0)));
    assert_eq!(GizmoDepthMode::from_raw(2, 1.0), Some(GizmoDepthMode::Overlay));
    assert_eq!(GizmoDepthMode::from_raw(1, -0.1), None);
    assert_eq!(GizmoDepthMode::from_raw(3, 0.5), None);
}

#[test]
fn extend_filtered_skips_zero_opacity_non_empty_batch() {
    let mut g = Gizmos2D::new();
    g.line(Vector2::ZERO, Vector2::UNIT_X, Color::WHITE);
    let mut src = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut src);
    assert!(!src.is_empty());

    let mut out = GizmoPrimitiveBatch::default();
    out.extend_filtered(
        &src,
        &GizmoBatchTransform {
            group: GizmoGroupConfig {
                enabled: true,
                opacity: 0.0,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert!(out.is_empty());
}

#[test]
fn tick_cap_places_symmetric_perpendicular_endpoints() {
    let mut g = Gizmos3D::new();
    {
        let mut s = g.with_cap(GizmoCap::Tick);
        s.line(Vector3::ZERO, (Vec3::X * 2.0).to_script(), Color::WHITE);
    }
    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut out);
    assert_eq!(out.segments.len(), 2);
    let tick_a = Vec3::from_slice(&out.segments[1].a[..3]);
    let tick_b = Vec3::from_slice(&out.segments[1].b[..3]);
    assert!(tick_a.abs_diff_eq(Vec3::new(2.0, 0.0, 0.15), 1e-5));
    assert!(tick_b.abs_diff_eq(Vec3::new(2.0, 0.0, -0.15), 1e-5));
}

#[test]
fn arc_and_circle_tessellation_step_count_scales_with_sweep() {
    let mut arc_g = Gizmos3D::new();
    arc_g.arc(
        Vector3::ZERO,
        Vector3::UNIT_Y,
        Vector3::UNIT_X,
        1.0,
        core::f32::consts::PI,
        Color::WHITE,
    );
    assert_eq!(arc_g.recorder.total_segments(), 12);

    let mut circ_g = Gizmos3D::new();
    circ_g.circle(Vector3::ZERO, Vector3::UNIT_Y, 1.0, Color::WHITE);
    assert_eq!(circ_g.recorder.total_segments(), 24);
}

#[test]
fn annulus_2d_inner_rim_vertices_offset_from_center() {
    let mut g = Gizmos2D::new();
    g.annulus(Vector2::new(5.0, 7.0), 1.0, 2.0, 0.0, 1.5, Color::WHITE);
    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut out);
    assert_eq!(out.triangles.len(), 24);
    let a1 = 1.5_f32 / 12.0;
    let expected_i1 = Vec3::new(5.0 + a1.cos(), 7.0 + a1.sin(), 0.0);
    assert!(Vec3::from_slice(&out.triangles[1].p2[..3]).abs_diff_eq(expected_i1, 1e-4));
}

#[test]
fn sphere_filled_stacks_sweep_from_south_pole_to_north_pole() {
    let mut g = Gizmos3D::new();
    g.sphere_filled(Vector3::ZERO, 1.0, Color::BLUE);
    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut out);
    assert_eq!(out.triangles.len(), 320);

    let phi1 = core::f32::consts::PI * 0.1 - core::f32::consts::FRAC_PI_2;
    let expected_p10 = Vec3::new(phi1.cos(), phi1.sin(), 0.0);
    assert!(Vec3::from_slice(&out.triangles[0].p0[..3]).abs_diff_eq(Vec3::NEG_Y, 1e-5));
    assert!(Vec3::from_slice(&out.triangles[0].p1[..3]).abs_diff_eq(expected_p10, 1e-5));
}

#[test]
fn cylinder_3d_side_struts_span_from_negative_to_positive_half_height() {
    let mut g = Gizmos3D::new();
    g.cylinder(NodePose3D::IDENTITY, 1.0, 2.0, Color::WHITE);
    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut out);
    assert_eq!(out.segments.len(), 52);

    let expected = [
        (Vec3::new(1.0, -2.0, 0.0), Vec3::new(1.0, 2.0, 0.0)),
        (Vec3::new(-1.0, -2.0, 0.0), Vec3::new(-1.0, 2.0, 0.0)),
        (Vec3::new(0.0, -2.0, 1.0), Vec3::new(0.0, 2.0, 1.0)),
        (Vec3::new(0.0, -2.0, -1.0), Vec3::new(0.0, 2.0, -1.0)),
    ];
    for (idx, (exp_a, exp_b)) in expected.iter().enumerate() {
        let seg = &out.segments[48 + idx];
        assert!(Vec3::from_slice(&seg.a[..3]).abs_diff_eq(*exp_a, 1e-5));
        assert!(Vec3::from_slice(&seg.b[..3]).abs_diff_eq(*exp_b, 1e-5));
    }
}

#[test]
fn grid_3d_places_both_endpoints_on_grid_plane() {
    let mut g = Gizmos3D::new();
    g.grid(
        Vector3::new(10.0, 20.0, 30.0),
        Vector3::UNIT_Y,
        Vector2::ONE,
        2,
        2,
        Color::WHITE,
    );
    let mut out = GizmoPrimitiveBatch::default();
    g.collect_into(&GizmoConfigStore::new(), &mut out);
    assert_eq!(out.segments.len(), 6);
    for seg in &out.segments {
        for pt in [seg.a, seg.b] {
            assert!((8.9..=11.1).contains(&pt[0]));
            assert!((pt[1] - 20.0).abs() < 1e-4);
            assert!((28.9..=31.1).contains(&pt[2]));
        }
    }
}

#[test]
fn retained_gizmo_3d_matches_immediate_gizmos_3d_for_all_added_members() {
    fn assert_matches_immediate(
        draw_gizmo: impl FnOnce(&mut RetainedGizmo3D),
        draw_immediate: impl FnOnce(&mut Gizmos3D),
    ) -> GizmoPrimitiveBatch {
        let mut gizmo = RetainedGizmo3D::new();
        draw_gizmo(&mut gizmo);
        let mut immediate = Gizmos3D::new();
        draw_immediate(&mut immediate);
        let mut expected = GizmoPrimitiveBatch::default();
        immediate.collect_into(&GizmoConfigStore::new(), &mut expected);
        assert_eq!(gizmo.batch, expected);
        gizmo.batch
    }

    let pose = NodePose3D::new(
        Vector3::new(1.0, 2.0, 3.0),
        Quat::from_rotation_y(0.5).to_script(),
        Vector3::new(1.5, 2.0, 0.5),
    );
    let wire_box_batch = assert_matches_immediate(
        |a| a.wire_box(pose, Vector3::new(2.0, 3.0, 4.0), Color::YELLOW),
        |g| g.wire_box(pose, Vector3::new(2.0, 3.0, 4.0), Color::YELLOW),
    );
    assert_eq!(wire_box_batch.segments.len(), 12);

    let ray_batch = assert_matches_immediate(
        |a| a.ray(Vector3::new(1.0, 2.0, 3.0), Vector3::new(0.0, 4.0, -1.0), Color::CYAN),
        |g| g.ray(Vector3::new(1.0, 2.0, 3.0), Vector3::new(0.0, 4.0, -1.0), Color::CYAN),
    );
    assert_eq!(ray_batch.segments.len(), 1);

    let pts = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 2.0, 0.0),
        Vec3::new(3.0, 2.0, -1.0),
    ];
    let polyline_open = assert_matches_immediate(
        |a| a.polyline(script_slice(&pts), false, Color::GREEN),
        |g| g.polyline(script_slice(&pts), false, Color::GREEN),
    );
    assert_eq!(polyline_open.segments.len(), 2);

    let polyline_closed = assert_matches_immediate(
        |a| a.polyline(script_slice(&pts), true, Color::GREEN),
        |g| g.polyline(script_slice(&pts), true, Color::GREEN),
    );
    assert_eq!(polyline_closed.segments.len(), 3);

    let custom_style = GizmoStyle::default()
        .with_line_width(5.0)
        .with_line_style(GizmoLineStyle::Dashed)
        .with_color(Color::new(0.5, 0.8, 0.2, 1.0));
    let nested_pose = NodePose3D::new(
        Vector3::new(-2.0, 0.5, 1.0),
        Quat::from_rotation_x(0.25).to_script(),
        Vector3::splat(2.0),
    );
    let scoped_batch = assert_matches_immediate(
        |a| {
            {
                let mut s: GizmoScope3D<'_, RetainedGizmo3D> = a.with_style(custom_style);
                s.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
                {
                    let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_color(Color::RED);
                    let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_line_width(9.0);
                    let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_pose(pose);
                    let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_pose(nested_pose);
                    s.line(Vector3::ZERO, Vector3::UNIT_Y, Color::WHITE);
                }
                s.line(Vector3::ZERO, Vector3::UNIT_Z, Color::WHITE);
            }
            a.line(Vector3::ZERO, Vector3::UNIT_X, Color::BLUE);
        },
        |g| {
            {
                let mut s: GizmoScope3D<'_, Gizmos3D> = g.with_style(custom_style);
                s.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
                {
                    let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_color(Color::RED);
                    let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_line_width(9.0);
                    let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_pose(pose);
                    let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_pose(nested_pose);
                    s.line(Vector3::ZERO, Vector3::UNIT_Y, Color::WHITE);
                }
                s.line(Vector3::ZERO, Vector3::UNIT_Z, Color::WHITE);
            }
            g.line(Vector3::ZERO, Vector3::UNIT_X, Color::BLUE);
        },
    );
    assert_eq!(scoped_batch.segments.len(), 4);
    assert!((scoped_batch.segments[0].width_px - 5.0).abs() < 1e-5);
    assert!((scoped_batch.segments[1].width_px - 9.0).abs() < 1e-5);
    assert!((scoped_batch.segments[2].width_px - 5.0).abs() < 1e-5);
    assert!((scoped_batch.segments[3].width_px - GizmoStyle::DEFAULT.line_width_px).abs() < 1e-5);

    let box_batch = assert_matches_immediate(
        |a| a.box_filled(pose, Vector3::new(2.0, 3.0, 4.0), Color::RED),
        |g| g.box_filled(pose, Vector3::new(2.0, 3.0, 4.0), Color::RED),
    );
    assert_eq!(box_batch.triangles.len(), 12);

    let sphere_batch = assert_matches_immediate(
        |a| a.sphere_filled(Vector3::new(1.0, -2.0, 3.0), 1.5, Color::BLUE),
        |g| g.sphere_filled(Vector3::new(1.0, -2.0, 3.0), 1.5, Color::BLUE),
    );
    assert!(!sphere_batch.triangles.is_empty());

    let circle_batch = assert_matches_immediate(
        |a| a.circle(Vector3::new(0.0, 1.0, 0.0), Vector3::UNIT_Y, 2.0, Color::GREEN),
        |g| g.circle(Vector3::new(0.0, 1.0, 0.0), Vector3::UNIT_Y, 2.0, Color::GREEN),
    );
    assert!(!circle_batch.segments.is_empty());
    assert!(circle_batch.triangles.is_empty());

    let circle_filled_batch = assert_matches_immediate(
        |a| a.circle_filled(Vector3::new(0.0, 1.0, 0.0), Vector3::UNIT_Y, 2.0, Color::YELLOW),
        |g| g.circle_filled(Vector3::new(0.0, 1.0, 0.0), Vector3::UNIT_Y, 2.0, Color::YELLOW),
    );
    assert!(!circle_filled_batch.triangles.is_empty());

    let arrow_batch = assert_matches_immediate(
        |a| a.arrow(Vector3::ZERO, Vector3::new(0.0, 3.0, 0.0), 0.5, Color::CYAN),
        |g| g.arrow(Vector3::ZERO, Vector3::new(0.0, 3.0, 0.0), 0.5, Color::CYAN),
    );
    assert!(!arrow_batch.segments.is_empty());

    let cross_batch = assert_matches_immediate(
        |a| a.cross(Vector3::new(1.0, 2.0, 3.0), 2.0, Color::MAGENTA),
        |g| g.cross(Vector3::new(1.0, 2.0, 3.0), 2.0, Color::MAGENTA),
    );
    assert_eq!(cross_batch.segments.len(), 3);

    let marker_batch = assert_matches_immediate(
        |a| a.marker(Vector3::new(2.0, 3.0, 4.0), 10.0, GizmoMarkerShape::Diamond, Color::RED),
        |g| g.marker(Vector3::new(2.0, 3.0, 4.0), 10.0, GizmoMarkerShape::Diamond, Color::RED),
    );
    assert_eq!(marker_batch.markers.len(), 1);

    let icon = icon_texture("test://gizmo-gizmo-icon");
    let icon_batch = assert_matches_immediate(
        |a| a.icon(Vector3::new(0.0, 4.0, 0.0), icon, 24.0, Color::WHITE),
        |g| g.icon(Vector3::new(0.0, 4.0, 0.0), icon, 24.0, Color::WHITE),
    );
    assert_eq!(icon_batch.icons.len(), 1);
    assert_eq!(icon_batch.icons[0].texture, icon);

    let label_batch = assert_matches_immediate(
        |a| a.label(Vector3::new(0.0, 5.0, 0.0), "retained-label", Color::WHITE, 12.0),
        |g| g.label(Vector3::new(0.0, 5.0, 0.0), "retained-label", Color::WHITE, 12.0),
    );
    assert_eq!(label_batch.labels.len(), 1);
    assert_eq!(label_batch.labels[0].text, "retained-label");
    assert_eq!(label_batch.labels[0].font_size_px, 12.0);
}

#[test]
fn gizmo_scope_2d_and_3d_restore_style_and_matrix_for_both_targets() {
    let style_a = GizmoStyle::default().with_line_width(6.0).with_color(Color::RED);
    let style_b = style_a.with_line_width(10.0).with_color(Color::GREEN);
    let pose_2d_a = NodePose2D::new(Vector2::new(4.0, 2.0), 0.0, Vector2::ONE);
    let pose_2d_b = NodePose2D::new(Vector2::new(1.0, -3.0), 0.0, Vector2::splat(2.0));

    let mut g2 = Gizmos2D::new();
    {
        let mut s: GizmoScope2D<'_, Gizmos2D> = g2.with_style(style_a);
        let mut s: GizmoScope2D<'_, Gizmos2D> = s.with_pose(pose_2d_a);
        s.line(Vector2::ZERO, Vector2::UNIT_X, Color::WHITE);
        {
            let mut s: GizmoScope2D<'_, Gizmos2D> = s.with_style(style_b);
            let mut s: GizmoScope2D<'_, Gizmos2D> = s.with_pose(pose_2d_b);
            s.line(Vector2::ZERO, Vector2::UNIT_Y, Color::WHITE);
        }
        s.line(Vector2::ZERO, Vector2::UNIT_Y, Color::WHITE);
    }
    g2.line(Vector2::ZERO, Vector2::UNIT_X, Color::BLUE);

    let mut expected_2d = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut expected_2d);

    let mut gizmo2 = RetainedGizmo2D::new();
    {
        let mut s: GizmoScope2D<'_, RetainedGizmo2D> = gizmo2.with_style(style_a);
        let mut s: GizmoScope2D<'_, RetainedGizmo2D> = s.with_pose(pose_2d_a);
        s.line(Vector2::ZERO, Vector2::UNIT_X, Color::WHITE);
        {
            let mut s: GizmoScope2D<'_, RetainedGizmo2D> = s.with_style(style_b);
            let mut s: GizmoScope2D<'_, RetainedGizmo2D> = s.with_pose(pose_2d_b);
            s.line(Vector2::ZERO, Vector2::UNIT_Y, Color::WHITE);
        }
        s.line(Vector2::ZERO, Vector2::UNIT_Y, Color::WHITE);
    }
    gizmo2.line(Vector2::ZERO, Vector2::UNIT_X, Color::BLUE);

    assert_eq!(gizmo2.batch, expected_2d);
    assert_eq!(gizmo2.batch.segments.len(), 4);
    assert!((gizmo2.batch.segments[0].width_px - 6.0).abs() < 1e-5);
    assert!((gizmo2.batch.segments[1].width_px - 10.0).abs() < 1e-5);
    assert!((gizmo2.batch.segments[2].width_px - 6.0).abs() < 1e-5);
    assert!((gizmo2.batch.segments[3].width_px - GizmoStyle::DEFAULT.line_width_px).abs() < 1e-5);
    assert!((gizmo2.batch.segments[3].a[0]).abs() < 1e-5);
    assert!((gizmo2.batch.segments[3].b[0] - 1.0).abs() < 1e-5);

    let pose_3d_a = NodePose3D::new(Vector3::new(3.0, 1.0, -2.0), Quaternion::IDENTITY, Vector3::ONE);
    let pose_3d_b = NodePose3D::new(Vector3::new(0.0, 2.0, 5.0), Quaternion::IDENTITY, Vector3::splat(2.0));

    let mut g3 = Gizmos3D::new();
    {
        let mut s: GizmoScope3D<'_, Gizmos3D> = g3.with_style(style_a);
        let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_pose(pose_3d_a);
        s.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
        {
            let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_style(style_b);
            let mut s: GizmoScope3D<'_, Gizmos3D> = s.with_pose(pose_3d_b);
            s.line(Vector3::ZERO, Vector3::UNIT_Y, Color::WHITE);
        }
        s.line(Vector3::ZERO, Vector3::UNIT_Z, Color::WHITE);
    }
    g3.line(Vector3::ZERO, Vector3::UNIT_X, Color::BLUE);

    let mut expected_3d = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut expected_3d);

    let mut gizmo3 = RetainedGizmo3D::new();
    {
        let mut s: GizmoScope3D<'_, RetainedGizmo3D> = gizmo3.with_style(style_a);
        let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_pose(pose_3d_a);
        s.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
        {
            let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_style(style_b);
            let mut s: GizmoScope3D<'_, RetainedGizmo3D> = s.with_pose(pose_3d_b);
            s.line(Vector3::ZERO, Vector3::UNIT_Y, Color::WHITE);
        }
        s.line(Vector3::ZERO, Vector3::UNIT_Z, Color::WHITE);
    }
    gizmo3.line(Vector3::ZERO, Vector3::UNIT_X, Color::BLUE);

    assert_eq!(gizmo3.batch, expected_3d);
    assert_eq!(gizmo3.batch.segments.len(), 4);
    assert!((gizmo3.batch.segments[0].width_px - 6.0).abs() < 1e-5);
    assert!((gizmo3.batch.segments[1].width_px - 10.0).abs() < 1e-5);
    assert!((gizmo3.batch.segments[2].width_px - 6.0).abs() < 1e-5);
    assert!((gizmo3.batch.segments[3].width_px - GizmoStyle::DEFAULT.line_width_px).abs() < 1e-5);
    assert!((gizmo3.batch.segments[3].a[0]).abs() < 1e-5);
    assert!((gizmo3.batch.segments[3].b[0] - 1.0).abs() < 1e-5);
}

#[test]
fn retained_gizmo_2d_scopes_and_primitives_match_gizmos_2d() {
    let icon = icon_texture("test://gizmo-gizmo-2d-icon");
    let poly = [Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(1.0, 2.0)];
    let pose = NodePose2D::new(Vector2::new(3.0, -1.0), 0.25, Vector2::ONE);

    let mut g2 = Gizmos2D::new();
    {
        let mut s = g2.with_color(Color::RED);
        let mut s = s.with_line_width(4.5);
        let mut s = s.with_pose(pose);
        s.ray(Vector2::ZERO, Vector2::new(1.0, 2.0), Color::WHITE);
        s.polyline(script_slice(&poly), true, Color::GREEN);
        s.circle_filled(Vector2::new(1.0, 1.0), 0.75, Color::BLUE);
        s.rect_filled(Vector2::new(-1.0, 2.0), Vector2::new(2.0, 1.0), 0.5, Color::YELLOW);
        s.polygon(script_slice(&poly), Color::CYAN);
        s.polygon_filled(script_slice(&poly), Color::MAGENTA);
        s.arrow(Vector2::ZERO, Vector2::new(2.0, 0.0), 0.3, Color::WHITE);
        s.cross(Vector2::new(0.5, -0.5), 1.0, Color::WHITE);
        s.marker(Vector2::new(1.0, 0.0), 10.0, GizmoMarkerShape::Diamond, Color::WHITE);
        s.icon(Vector2::new(0.0, 1.0), icon, 20.0, Color::WHITE);
        s.label(Vector2::new(2.0, 2.0), "default-2d", Color::WHITE, 12.0);
        s.label(Vector2::new(2.0, 3.0), "sized-2d", Color::WHITE, 18.0);
    }

    let mut expected = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut expected);

    let mut gizmo = RetainedGizmo2D::new();
    {
        let mut s = gizmo.with_color(Color::RED);
        let mut s = s.with_line_width(4.5);
        let mut s = s.with_pose(pose);
        s.ray(Vector2::ZERO, Vector2::new(1.0, 2.0), Color::WHITE);
        s.polyline(script_slice(&poly), true, Color::GREEN);
        s.circle_filled(Vector2::new(1.0, 1.0), 0.75, Color::BLUE);
        s.rect_filled(Vector2::new(-1.0, 2.0), Vector2::new(2.0, 1.0), 0.5, Color::YELLOW);
        s.polygon(script_slice(&poly), Color::CYAN);
        s.polygon_filled(script_slice(&poly), Color::MAGENTA);
        s.arrow(Vector2::ZERO, Vector2::new(2.0, 0.0), 0.3, Color::WHITE);
        s.cross(Vector2::new(0.5, -0.5), 1.0, Color::WHITE);
        s.marker(Vector2::new(1.0, 0.0), 10.0, GizmoMarkerShape::Diamond, Color::WHITE);
        s.icon(Vector2::new(0.0, 1.0), icon, 20.0, Color::WHITE);
        s.label(Vector2::new(2.0, 2.0), "default-2d", Color::WHITE, 12.0);
        s.label(Vector2::new(2.0, 3.0), "sized-2d", Color::WHITE, 18.0);
    }

    assert_eq!(gizmo.batch, expected);
    assert_eq!(gizmo.batch.labels.len(), 2);
    assert!((gizmo.batch.labels[0].font_size_px - 12.0).abs() < 1e-5);
    assert!((gizmo.batch.labels[1].font_size_px - 18.0).abs() < 1e-5);
}

#[test]
fn retained_gizmo_3d_label_applies_and_clamps_font_size() {
    let mut gizmo = RetainedGizmo3D::new();
    gizmo.label(Vector3::ZERO, "default", Color::WHITE, 12.0);
    gizmo.label(Vector3::UNIT_X, "large", Color::YELLOW, 24.0);
    gizmo.label(Vector3::UNIT_Y, "tiny", Color::RED, 0.25);

    assert_eq!(gizmo.batch.labels.len(), 3);
    assert!((gizmo.batch.labels[0].font_size_px - 12.0).abs() < 1e-5);
    assert!((gizmo.batch.labels[1].font_size_px - 24.0).abs() < 1e-5);
    assert!((gizmo.batch.labels[2].font_size_px - 6.0).abs() < 1e-5);
}

#[test]
fn gizmos_2d_and_3d_with_join_override_and_restore() {
    let mut g2 = Gizmos2D::new();
    {
        let mut s = g2.with_join(GizmoLineJoin::Round);
        s.line(Vector2::ZERO, Vector2::UNIT_X, Color::WHITE);
    }
    g2.line(Vector2::ZERO, Vector2::UNIT_Y, Color::WHITE);

    let mut out2 = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut out2);
    assert_eq!(out2.segments.len(), 2);
    assert_eq!(unpack_join(out2.segments[0].style_flags), GizmoLineJoin::Round);
    assert_eq!(unpack_join(out2.segments[1].style_flags), GizmoLineJoin::Miter);

    let mut g3 = Gizmos3D::new();
    {
        let mut s = g3.with_join(GizmoLineJoin::Bevel);
        s.line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
    }
    g3.line(Vector3::ZERO, Vector3::UNIT_Y, Color::WHITE);

    let mut out3 = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut out3);
    assert_eq!(out3.segments.len(), 2);
    assert_eq!(unpack_join(out3.segments[0].style_flags), GizmoLineJoin::Bevel);
    assert_eq!(unpack_join(out3.segments[1].style_flags), GizmoLineJoin::Miter);
}

#[test]
fn an_icon_takes_every_texture_kind_and_a_nil_texture_records_nothing() {
    let id = AssetId::from_stable_name("test://icon-kinds");
    let textures = [
        texture_ref_from_parts(TextureRefParts::Texture(id)),
        texture_ref_from_parts(TextureRefParts::RenderTexture(id)),
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(0x0000_0002_0000_0005)),
        texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(0x0000_0003_0000_0006)),
    ];

    let mut g3 = Gizmos3D::new();
    let mut retained3 = RetainedGizmo3D::new();
    let mut g2 = Gizmos2D::new();
    let mut retained2 = RetainedGizmo2D::new();
    for texture in textures.into_iter().chain([TextureRef::nil()]) {
        g3.icon(Vector3::UNIT_Y, texture, 24.0, Color::WHITE);
        retained3.icon(Vector3::UNIT_Y, texture, 24.0, Color::WHITE);
        g2.icon(Vector2::UNIT_X, texture, 24.0, Color::WHITE);
        retained2.icon(Vector2::UNIT_X, texture, 24.0, Color::WHITE);
    }

    let mut batch3 = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch3);
    let mut batch2 = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut batch2);
    for icons in [
        &batch3.icons,
        &retained3.batch.icons,
        &batch2.icons,
        &retained2.batch.icons,
    ] {
        let recorded: Vec<TextureRef> = icons.iter().map(|icon| icon.texture).collect();
        assert_eq!(recorded, textures);
    }

    let mut nil_only = Gizmos3D::new();
    nil_only
        .with_duration(1.0)
        .icon(Vector3::ZERO, TextureRef::nil(), 24.0, Color::WHITE);
    assert!(nil_only.recorder.is_empty());
    let mut nil_retained = RetainedGizmo2D::new();
    nil_retained.icon(Vector2::ZERO, TextureRef::nil(), 24.0, Color::WHITE);
    assert!(nil_retained.is_empty());
}
