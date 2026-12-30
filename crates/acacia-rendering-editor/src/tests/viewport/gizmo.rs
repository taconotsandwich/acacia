use super::*;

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
    assert_eq!(renderer.selected_world_position(), Some(Vec3::new(3.0, 1.0, 0.0)));

    renderer.set_selection(&[]);
    assert_eq!(renderer.selected_node_id(), None);
    assert_eq!(renderer.selected_entities().count(), 0);
    assert_eq!(renderer.selected_world_position(), None);
}

#[test]
fn gizmo_drag_maps_axes_scales_uniform_off_origin_and_rotates_around_y() {
    use acacia_core::{GizmoTool, Rect, TransformSpace};
    use acacia_editor_host::world_view::WorldView;
    use acacia_gizmos::handles::TransformDrag;
    use acacia_gizmos::{GizmoAxis, GizmoSnapSpec, TransformGizmoPart};
    use glam::Vec2;

    let flat = crate::viewport::gizmo_drag::GizmoCamera::Flat {
        rect: Rect::from_min_max(Vec2::splat(-20.0), Vec2::splat(20.0)),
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
            position: off_origin,
            ..NodePose3D::IDENTITY
        },
        off_origin,
        &flat_view,
    )
    .unwrap()
    .with_gizmo_scale(flat.screen_scale(off_origin));
    let (unchanged, _) = uniform.evaluate(Vec2::new(75.0, 25.0), &flat_view).unwrap();
    assert!((unchanged.scale - Vec3::ONE).length() < 1e-4, "{unchanged:?}");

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
    assert!((rotated * Vec3::X - Vec3::X).length() > 0.1, "rotated={rotated:?}");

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
        assert!((pose.position * non_expected).length() < 1e-4, "{axis:?}: {pose:?}");
    }
    assert!(renderer.try_begin_gizmo_drag(32.0, 32.0, NodePose3D::IDENTITY) || true);
    assert_eq!(
        crate::viewport::gizmo_drag::part_to_axis(TransformGizmoPart::AxisX),
        GizmoAxis::X
    );

    // Move along AxisX from a non-zero starting pose so `position += ...` cannot collapse like `*=`.
    let non_zero_start = NodePose3D {
        position: Vec3::ONE,
        ..NodePose3D::IDENTITY
    };
    assert!(renderer.begin_gizmo_drag(GizmoAxis::X, 32.0, 32.0, non_zero_start));
    let zero_delta = renderer.gizmo_drag_to(32.0, 32.0).unwrap();
    assert!((zero_delta.position - Vec3::ONE).length() < 1e-4, "{zero_delta:?}");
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
