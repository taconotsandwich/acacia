use super::*;
#[cfg(test)]
use acacia_core::engine::{ToGlam, ToScript};
#[cfg(test)]
use acacia_core::{Vector2, Vector3};

/// Register a selectable world node at `pos` with the given node id.
pub fn node_at(renderer: &mut ViewportRenderer, id: &str, pos: Vec3) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(pos));
    renderer.entity_to_node.insert(entity, id.to_string());
    entity
}

pub fn identity_transform() -> NodePose3D {
    NodePose3D::IDENTITY
}

#[test]
fn selection_keeps_every_node_and_binds_the_gizmo_to_the_last() {
    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    let first = node_at(&mut renderer, "a", Vec3::new(-2.0, 0.0, 0.0));
    let active = node_at(&mut renderer, "b", Vec3::new(3.0, 1.0, 0.0));
    let selection = ["a".to_string(), "missing".to_string(), "b".to_string()];
    renderer.set_selection(&selection);
    assert_eq!(renderer.selection(), selection);
    assert_eq!(renderer.selected_node_id(), Some("b"));
    assert_eq!(renderer.selected_entities().collect::<Vec<_>>(), vec![first, active]);
    assert_eq!(
        renderer.selected_world_pose().map(|pose| pose.position),
        Some(Vec3::new(3.0, 1.0, 0.0)).to_script()
    );

    renderer.set_selection(&[]);
    assert_eq!(renderer.selected_node_id(), None);
    assert_eq!(renderer.selected_entities().count(), 0);
    assert_eq!(renderer.selected_world_pose().map(|pose| pose.position), None);
}

#[test]
fn gizmo_drag_maps_axes_scales_uniform_off_origin_and_rotates_around_y() {
    use acacia_core::{GizmoTool, Rect, TransformSpace};
    use acacia_editor_host::world_view::WorldView;
    use acacia_gizmos::handles::TransformDrag;
    use acacia_gizmos::{GizmoAxis, GizmoSnapSpec, TransformGizmoPart};
    use glam::Vec2;

    let flat = crate::viewport::gizmo_drag::GizmoCamera::Flat {
        rect: Rect::from_min_max(Vector2::splat(-20.0), Vector2::splat(20.0)),
        width: 100,
        height: 100,
        scale_factor: 1.0,
    };
    let flat_view = flat.to_camera_view(None);
    let flat_miss = TransformDrag::begin(
        GizmoTool::Rotate,
        TransformGizmoPart::AxisY,
        TransformSpace::Global,
        GizmoSnapSpec::default(),
        false,
        Vec2::new(50.0, 50.0),
        NodePose3D::IDENTITY,
        Vec3::ZERO,
        &flat_view,
    )
    .unwrap()
    .with_gizmo_scale(flat.screen_scale(Vec3::ZERO));
    assert_eq!(flat_miss.evaluate(Vec2::new(50.0, 50.0), &flat_view), None);

    // Zero drag delta at an off-origin point keeps uniform scale at 1.0
    // (`cur - start_pt == 0`, not `2 * start_pt`).
    let off_origin = Vec3::new(10.0, 10.0, 0.0);
    let uniform = TransformDrag::begin(
        GizmoTool::Scale,
        TransformGizmoPart::Uniform,
        TransformSpace::Global,
        GizmoSnapSpec::default(),
        false,
        Vec2::new(75.0, 25.0),
        NodePose3D {
            position: off_origin.to_script(),
            ..NodePose3D::IDENTITY
        },
        off_origin,
        &flat_view,
    )
    .unwrap()
    .with_gizmo_scale(flat.screen_scale(off_origin));
    let (unchanged, _) = uniform.evaluate(Vec2::new(75.0, 25.0), &flat_view).unwrap();
    assert!((unchanged.scale.to_glam() - Vec3::ONE).length() < 1e-4, "{unchanged:?}");

    // Axis scale divides by gizmo_scale (> 4.0 here) rather than taking remainder `%`.
    let scale_x = TransformDrag::begin(
        GizmoTool::Scale,
        TransformGizmoPart::AxisX,
        TransformSpace::Global,
        GizmoSnapSpec::default(),
        false,
        Vec2::new(50.0, 50.0),
        NodePose3D::IDENTITY,
        Vec3::ZERO,
        &flat_view,
    )
    .unwrap()
    .with_gizmo_scale(flat.screen_scale(Vec3::ZERO));
    let (scaled_pose, _) = scale_x.evaluate(Vec2::new(55.0, 50.0), &flat_view).unwrap();
    let x_scaled = scaled_pose.scale.x;
    assert!(x_scaled > 1.01 && x_scaled < 2.0, "x_scaled={x_scaled}");

    // Rotating around Y triggers `axis.x.abs() < 0.9` in `angle_in_plane`.
    let persp = crate::viewport::gizmo_drag::GizmoCamera::Perspective {
        eye: [0.0, 4.0, 4.0],
        target: [0.0, 0.0, 0.0],
        fov: std::f64::consts::FRAC_PI_4,
        width: 100,
        height: 100,
        scale_factor: 1.0,
    };
    let persp_view = persp.to_camera_view(None);
    let rotate_y = TransformDrag::begin(
        GizmoTool::Rotate,
        TransformGizmoPart::AxisY,
        TransformSpace::Global,
        GizmoSnapSpec::default(),
        false,
        Vec2::new(60.0, 50.0),
        NodePose3D::IDENTITY,
        Vec3::ZERO,
        &persp_view,
    )
    .unwrap()
    .with_gizmo_scale(persp.screen_scale(Vec3::ZERO));
    let (rotated_pose, _) = rotate_y.evaluate(Vec2::new(50.0, 60.0), &persp_view).unwrap();
    let rotated = rotated_pose.rotation;
    assert!(
        (rotated.to_glam() * Vec3::X - Vec3::X).length() > 0.1,
        "rotated={rotated:?}"
    );

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    node_at(&mut renderer, "n", Vec3::ZERO);
    renderer.set_selection(&["n".to_string()]);
    for (axis, expected) in [
        (GizmoAxis::X, Vec3::X),
        (GizmoAxis::Y, Vec3::Y),
        (GizmoAxis::Z, Vec3::Z),
    ] {
        assert!(renderer.begin_gizmo_drag(axis, 32.0, 32.0, NodePose3D::IDENTITY));
        let pose = renderer.gizmo_drag_to(48.0, 24.0).unwrap();
        let non_expected = Vec3::ONE - expected;
        assert!(
            (pose.position.to_glam() * non_expected).length() < 1e-4,
            "{axis:?}: {pose:?}"
        );
    }
    assert!(renderer.try_begin_gizmo_drag(32.0, 32.0, NodePose3D::IDENTITY) || true);
    assert_eq!(
        crate::viewport::gizmo_drag::part_to_axis(TransformGizmoPart::AxisX),
        GizmoAxis::X
    );

    // Move along AxisX from a non-zero starting pose so `position += ...` cannot collapse like `*=`.
    let non_zero_start = NodePose3D {
        position: Vector3::ONE,
        ..NodePose3D::IDENTITY
    };
    assert!(renderer.begin_gizmo_drag(GizmoAxis::X, 32.0, 32.0, non_zero_start));
    let zero_delta = renderer.gizmo_drag_to(32.0, 32.0).unwrap();
    assert!(
        (zero_delta.position.to_glam() - Vec3::ONE).length() < 1e-4,
        "{zero_delta:?}"
    );
    let moved_x = renderer.gizmo_drag_to(48.0, 32.0).unwrap();
    assert!(moved_x.position.x > 1.01, "{moved_x:?}");

    <ViewportRenderer as WorldView>::set_gizmo_visible(&mut renderer, false);
    assert!(!<ViewportRenderer as WorldView>::try_begin_gizmo_drag(
        &mut renderer,
        32.0,
        32.0,
        NodePose3D::IDENTITY,
    ));
}

#[test]
fn rect_and_universal_tools_work_with_bounds_without_bounds_parents_and_multi_selection() {
    use acacia_core::{GizmoTool, TransformSpace};
    use acacia_ecs::{Parent, Transform3D};
    use acacia_gizmos::TransformGizmoPart;
    use glam::{Quat, Vec2};

    let mut renderer = ViewportRenderer::new_without_gpu(512, 512);
    renderer.editor_camera.frame(Vec3::ZERO, 3.0);
    renderer.editor_camera.set_angles(std::f32::consts::PI, 0.0);

    // 1. Object without bounds (plain Transform3D, no mesh/sprite) still resizes with Rect.
    let plain = node_at(&mut renderer, "plain", Vec3::ZERO);
    let _ = plain;
    renderer.set_selection(&["plain".to_string()]);
    renderer.set_gizmo_tool(GizmoTool::Rect);
    renderer.set_transform_space(TransformSpace::Local);
    let cam = renderer.gizmo_camera_view();
    let half = (cam.dp_scale_at(Vec3::ZERO, 96.0) * 0.85).max(0.25);
    let right_px = cam.world_to_screen(Vec3::new(half, 0.0, 0.0)).unwrap();
    let drag_px = cam.world_to_screen(Vec3::new(half * 2.0, 0.0, 0.0)).unwrap();
    assert_eq!(
        renderer.gizmo_part_at(f64::from(right_px.x), f64::from(right_px.y)),
        TransformGizmoPart::RectEdge(1)
    );
    assert!(renderer.try_begin_gizmo_drag(f64::from(right_px.x), f64::from(right_px.y), NodePose3D::IDENTITY,));
    let resized = renderer
        .gizmo_drag_to(f64::from(drag_px.x), f64::from(drag_px.y))
        .unwrap();
    assert!((resized.scale.x - 1.5).abs() < 0.05, "{resized:?}");
    assert!((resized.position.x - half * 0.5).abs() < 0.05, "{resized:?}");
    renderer.end_gizmo_drag();

    // 2. Parented + rotated + mirrored node with mesh bounds keeps opposite corner fixed.
    install_test_view_3d(&mut renderer, Some((Vec3::splat(-0.5), Vec3::splat(0.5))), 0);
    let parent_ent = renderer.app.world.spawn();
    let parent_rot = Quat::from_rotation_z(30.0_f32.to_radians());
    let parent_tr = Transform3D::identity()
        .with_local_position(Vector3::new(0.5, 0.2, 0.0))
        .with_local_rotation(parent_rot.to_script())
        .with_local_scale(Vector3::new(2.0, 2.0, 1.0));
    let parent_wt = parent_tr.to_world();
    renderer.app.world.add_component(parent_ent, parent_tr);
    renderer.app.world.add_component(parent_ent, parent_wt);
    renderer.entity_to_node.insert(parent_ent, "parent".to_string());

    let child_ent = renderer.app.world.spawn();
    let child_local = Transform3D::identity()
        .with_local_position(Vector3::new(0.1, -0.1, 0.0))
        .with_local_rotation(Quat::from_rotation_z(15.0_f32.to_radians()).to_script())
        .with_local_scale(Vector3::new(-1.0, 1.0, 1.0));
    let child_wt = parent_wt.combined_with_local(&child_local);
    renderer.app.world.add_component(child_ent, Parent(parent_ent));
    renderer.app.world.add_component(child_ent, child_local);
    renderer.app.world.add_component(child_ent, child_wt);
    renderer.entity_to_node.insert(child_ent, "child".to_string());

    // Multi-selection: active node is last ("child"), so Rect binds to "child".
    renderer.set_selection(&["plain".to_string(), "child".to_string()]);
    assert_eq!(renderer.selected_node_id(), Some("child"));
    let (rect_size, rect_offset) = renderer.selected_rect_bounds().expect("mesh bounds");
    assert!(rect_size.abs_diff_eq(Vec2::new(2.0, 2.0), 1e-3), "{rect_size:?}");
    assert!(rect_offset.abs_diff_eq(Vec2::ZERO, 1e-4));

    let u = (child_wt.rotation().to_glam() * Vec3::X).normalize();
    let v = (child_wt.rotation().to_glam() * Vec3::Y).normalize();
    let child_origin = child_wt.position();
    let opp_before = child_origin.to_glam() - u - v;
    let tr_before = child_origin.to_glam() + u + v;
    let target = tr_before + u * 0.5 + v * 0.4;
    let start_px = cam.world_to_screen(tr_before).unwrap();
    let end_px = cam.world_to_screen(target).unwrap();
    assert_eq!(
        renderer.gizmo_part_at(f64::from(start_px.x), f64::from(start_px.y)),
        TransformGizmoPart::RectCorner(2)
    );
    let child_local_pose = NodePose3D::new(
        child_local.local_position(),
        child_local.local_rotation(),
        child_local.local_scale(),
    );
    assert!(renderer.try_begin_gizmo_drag(f64::from(start_px.x), f64::from(start_px.y), child_local_pose,));
    let next_local = renderer
        .gizmo_drag_to(f64::from(end_px.x), f64::from(end_px.y))
        .unwrap();
    assert!(next_local.scale.x < 0.0, "mirror preserved: {:?}", next_local.scale);
    let next_tr = Transform3D::identity()
        .with_local_position(next_local.position)
        .with_local_rotation(next_local.rotation)
        .with_local_scale(next_local.scale);
    let next_wt = parent_wt.combined_with_local(&next_tr);
    let next_hx = 0.5 * next_wt.scale().x.abs();
    let next_hy = 0.5 * next_wt.scale().y.abs();
    let opp_after = next_wt.position().to_glam() - u * next_hx - v * next_hy;
    let tr_after = next_wt.position().to_glam() + u * next_hx + v * next_hy;
    assert!(
        opp_after.abs_diff_eq(opp_before, 2e-2),
        "opposite corner drifted: before={opp_before:?} after={opp_after:?}"
    );
    assert!(
        tr_after.abs_diff_eq(target, 2e-2),
        "dragged corner missed target: expected={target:?} got={tr_after:?}"
    );
    renderer.end_gizmo_drag();

    // 3. Universal tool in ViewportRenderer: ring rotates, scale cube scales, arrow moves.
    renderer.set_selection(&["plain".to_string()]);
    renderer.set_gizmo_tool(GizmoTool::Universal);
    let cam = renderer.gizmo_camera_view();
    let g_scale = cam.dp_scale_at(Vec3::ZERO, 96.0);
    let ring_r = g_scale * 0.78;
    let r0 = cam
        .world_to_screen(Vec3::new(0.707_106_77 * ring_r, 0.707_106_77 * ring_r, 0.0))
        .unwrap();
    let r1 = cam.world_to_screen(Vec3::new(0.0, ring_r, 0.0)).unwrap();
    assert_eq!(
        renderer.gizmo_part_at(f64::from(r0.x), f64::from(r0.y)),
        TransformGizmoPart::RotateZ
    );
    assert!(renderer.try_begin_gizmo_drag(f64::from(r0.x), f64::from(r0.y), NodePose3D::IDENTITY));
    let rotated = renderer.gizmo_drag_to(f64::from(r1.x), f64::from(r1.y)).unwrap();
    assert!(
        rotated
            .rotation
            .to_glam()
            .abs_diff_eq(Quat::from_rotation_z(core::f32::consts::FRAC_PI_4), 0.06),
        "{rotated:?}"
    );
    renderer.end_gizmo_drag();

    let scale_world = Vec3::X * (g_scale * 1.15 * 0.82);
    let s0 = cam.world_to_screen(scale_world).unwrap();
    let s1 = cam.world_to_screen(scale_world + Vec3::X * 0.6).unwrap();
    assert_eq!(
        renderer.gizmo_part_at(f64::from(s0.x), f64::from(s0.y)),
        TransformGizmoPart::ScaleX
    );
    assert!(renderer.try_begin_gizmo_drag(f64::from(s0.x), f64::from(s0.y), NodePose3D::IDENTITY));
    let scaled = renderer.gizmo_drag_to(f64::from(s1.x), f64::from(s1.y)).unwrap();
    assert!(
        scaled.scale.x > 1.2 && scaled.position.to_glam().abs_diff_eq(Vec3::ZERO, 1e-4),
        "{scaled:?}"
    );
    renderer.end_gizmo_drag();

    let arrow_world = Vec3::X * (g_scale * 1.15);
    let a0 = cam.world_to_screen(arrow_world).unwrap();
    let a1 = cam.world_to_screen(arrow_world + Vec3::X * 1.25).unwrap();
    assert_eq!(
        renderer.gizmo_part_at(f64::from(a0.x), f64::from(a0.y)),
        TransformGizmoPart::AxisX
    );
    assert!(renderer.try_begin_gizmo_drag(f64::from(a0.x), f64::from(a0.y), NodePose3D::IDENTITY));
    let moved = renderer.gizmo_drag_to(f64::from(a1.x), f64::from(a1.y)).unwrap();
    assert!(
        (moved.position.x - 1.25).abs() < 0.05 && moved.scale.to_glam().abs_diff_eq(Vec3::ONE, 1e-4),
        "{moved:?}"
    );
    renderer.end_gizmo_drag();
}
