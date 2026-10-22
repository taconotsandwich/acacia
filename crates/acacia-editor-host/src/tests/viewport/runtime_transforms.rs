use super::*;

#[test]
fn runtime_snapshot_updates_loaded_2d_transform_without_reloading_world() {
    let id = Uuid::new_v4();
    let authored = test_world(vec![node_2d(id, [0.0, 0.0])]);
    let live = test_world(vec![node_2d(id, [4.0, 5.0])]);
    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_world(&authored).unwrap();
    let before_count = renderer.world_entity_count();

    renderer.apply_runtime_snapshot(&live.nodes, &[]).unwrap();

    assert_eq!(renderer.world_entity_count(), before_count);
    let entity = renderer.app.world.lookup_by_id(id).unwrap();
    let transform = renderer
        .app
        .world
        .get_component::<LocalTransform2D>(entity)
        .unwrap();
    assert_eq!(transform.position, Vec2::new(4.0, 5.0));
}

#[test]
fn runtime_snapshot_applies_every_known_node_and_reports_an_unknown_one_once() {
    let known = Uuid::new_v4();
    let unknown = Uuid::new_v4();
    let authored = test_world(vec![node_2d(known, [0.0, 0.0])]);
    let live = |position| test_world(vec![node_2d(unknown, [1.0, 1.0]), node_2d(known, position)]);
    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_world(&authored).unwrap();
    let position = |renderer: &ViewportRenderer| {
        let entity = renderer.app.world.lookup_by_id(known).unwrap();
        renderer
            .app
            .world
            .get_component::<LocalTransform2D>(entity)
            .unwrap()
            .position
    };

    let err = renderer
        .apply_runtime_snapshot(&live([4.0, 5.0]).nodes, &[])
        .unwrap_err();
    assert!(
        err.contains(&unknown.to_string()),
        "unexpected error: {err}"
    );
    assert_eq!(position(&renderer), Vec2::new(4.0, 5.0));
    renderer
        .apply_runtime_snapshot(&live([6.0, 7.0]).nodes, &[])
        .expect("the unknown node is reported once");
    assert_eq!(position(&renderer), Vec2::new(6.0, 7.0));

    renderer.reload_world(&authored).unwrap();
    assert!(
        renderer
            .apply_runtime_snapshot(&live([6.0, 7.0]).nodes, &[])
            .is_err(),
        "a reloaded world reports it again"
    );
}

#[test]
fn runtime_snapshot_rejects_transform_dimension_mismatch() {
    let id = Uuid::new_v4();
    let authored = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let live = test_world(vec![node_2d(id, [4.0, 5.0])]);
    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_world(&authored).unwrap();

    let err = renderer
        .apply_runtime_snapshot(&live.nodes, &[])
        .unwrap_err();

    assert!(
        err.contains("has a 2D transform"),
        "unexpected error: {err}"
    );
}

/// Regression coverage for dogfood E1 (gizmo staleness after an inspector
/// transform edit): `reload_world` -- the call `reflect_world_to_viewport`
/// makes after every inspector edit -- must leave the reloaded entity's
/// `GlobalTransform3D` resolvable immediately, with no engine tick in
/// between, so `update_gizmo` (which always runs pre-tick; see
/// `rendering.rs`) can place and re-enable the gizmo on the very next call.
/// Goes through the real `load_node_file_into_world_with_sources` path
/// (unlike `gizmo_hidden_until_selection_then_follows_the_node`, which
/// synthesizes `GlobalTransform3D` directly via the `at`/`node_at` test
/// helpers and so never exercised this gap).
#[test]
fn gizmo_follows_the_node_immediately_after_a_reload_world_transform_edit() {
    let id = Uuid::new_v4();
    let before = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let after_edit = test_world(vec![node_3d(id, [2.5, 0.0, 0.0])]);

    let mut renderer = ViewportRenderer::new(256, 256);
    renderer.set_world(&before).unwrap();
    renderer.set_selection(Some(id.to_string()));
    renderer.update_gizmo();
    for &e in &renderer.gizmo_axes {
        assert!(
            draws_mesh(&renderer, e),
            "gizmo should be visible for the initial selection"
        );
    }

    // Simulate the inspector committing a transform edit: the reflect path
    // reloads the whole world from the (now-edited) authoring document, then
    // draws the gizmo -- both on the same frame, with no engine tick between
    // them (`update_gizmo` always runs pre-tick; see `rendering.rs`).
    renderer.reload_world(&after_edit).unwrap();
    renderer.update_gizmo();

    for &e in &renderer.gizmo_axes {
        assert!(
            draws_mesh(&renderer, e),
            "gizmo must stay visible immediately after a reload_world transform edit"
        );
    }
    let x_pos = renderer
        .app
        .world
        .get_component::<GlobalTransform3D>(renderer.gizmo_axes[0])
        .unwrap()
        .position;
    assert!(
        x_pos.x > 2.5,
        "X handle should sit past the edited node position, got {x_pos:?}"
    );
}

#[test]
fn debug_magenta_frame_detection_requires_nearly_full_frame() {
    let magenta = [255u8, 0, 255, 255].repeat(100);
    assert!(is_debug_magenta_frame(&magenta));

    let mut mixed = magenta;
    for px in mixed.as_chunks_mut::<4>().0.iter_mut().take(4) {
        px.copy_from_slice(&[0, 0, 0, 255]);
    }
    assert!(!is_debug_magenta_frame(&mixed));
}

#[test]
fn debug_magenta_contamination_rejects_partial_clear_leaks() {
    let mut pixels = [0u8, 0, 0, 255].repeat(100);
    for px in pixels.as_chunks_mut::<4>().0.iter_mut().take(5) {
        px.copy_from_slice(&[255, 0, 255, 255]);
    }
    assert!(is_debug_magenta_contaminated(&pixels));

    let mut small = [0u8, 0, 0, 255].repeat(100);
    for px in small.as_chunks_mut::<4>().0.iter_mut().take(4) {
        px.copy_from_slice(&[255, 0, 255, 255]);
    }
    assert!(!is_debug_magenta_contaminated(&small));
}

#[test]
fn transparent_frame_detection_rejects_uninitialized_readbacks() {
    let transparent = [0u8, 0, 0, 0].repeat(100);
    assert!(is_transparent_frame(&transparent));

    let mut visible = transparent;
    visible[3] = 255;
    assert!(!is_transparent_frame(&visible));
}

#[test]
fn restore_rgba_rect_replaces_only_protected_pixels() {
    let source = vec![
        1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255, 5, 5, 5, 255, 6, 6, 6, 255, 7, 7,
        7, 255, 8, 8, 8, 255, 9, 9, 9, 255,
    ];
    let mut target = vec![0; source.len()];

    restore_rgba_rect(&source, &mut target, 3, 3, [1, 1, 2, 1]);

    assert_eq!(&target[0..16], &[0; 16]);
    assert_eq!(&target[16..24], &source[16..24]);
    assert_eq!(&target[24..], &[0; 12]);
}
