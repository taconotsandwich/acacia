use super::*;
use acacia_core::{Vector2, Vector3};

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
    let transform = renderer.app.world.get_component::<Transform2D>(entity).unwrap();
    assert_eq!(transform.local_position(), Vector2::new(4.0, 5.0));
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
            .get_component::<Transform2D>(entity)
            .unwrap()
            .local_position()
    };

    let err = renderer
        .apply_runtime_snapshot(&live([4.0, 5.0]).nodes, &[])
        .unwrap_err();
    assert!(
        matches!(
            &err,
            ViewportError::RuntimeSnapshot(errors)
                if matches!(
                    errors.as_slice(),
                    [RuntimeSnapshotError::NodeNotLoaded { id, .. }] if *id == unknown
                )
        ),
        "unexpected error: {err}"
    );
    assert_eq!(position(&renderer), Vector2::new(4.0, 5.0));
    renderer
        .apply_runtime_snapshot(&live([6.0, 7.0]).nodes, &[])
        .expect("the unknown node is reported once");
    assert_eq!(position(&renderer), Vector2::new(6.0, 7.0));

    renderer.reload_world(&authored).unwrap();
    assert!(
        renderer.apply_runtime_snapshot(&live([6.0, 7.0]).nodes, &[]).is_err(),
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

    let err = renderer.apply_runtime_snapshot(&live.nodes, &[]).unwrap_err();

    assert!(
        matches!(
            &err,
            ViewportError::RuntimeSnapshot(errors)
                if matches!(
                    errors.as_slice(),
                    [RuntimeSnapshotError::MissingTransform2D { id: got, .. }] if *got == id
                )
        ),
        "unexpected error: {err}"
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
        1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255, 5, 5, 5, 255, 6, 6, 6, 255, 7, 7, 7, 255, 8, 8, 8, 255,
        9, 9, 9, 255,
    ];
    let mut target = vec![0; source.len()];

    restore_rgba_rect(&source, &mut target, 3, 3, [1, 1, 2, 1]);

    assert_eq!(&target[0..16], &[0; 16]);
    assert_eq!(&target[16..24], &source[16..24]);
    assert_eq!(&target[24..], &[0; 12]);
}

#[test]
fn refresh_imported_assets_adds_removed_mesh_count_from_zero() {
    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    install_test_view_3d(&mut renderer, None, 2);
    let refreshed = renderer.refresh_imported_assets(&[], &[AssetId::new()]).unwrap();
    assert_eq!(refreshed.meshes, 2);
}

#[test]
fn runtime_snapshot_updates_2d_rotation_and_scale_individually() {
    let id = Uuid::new_v4();
    let authored = test_world(vec![node_2d(id, [3.0, 4.0])]);
    let mut rotated_node = node_2d(id, [3.0, 4.0]);
    rotated_node.transform_2d.as_mut().unwrap().rotation = 0.5;
    let mut scaled_node = rotated_node.clone();
    scaled_node.transform_2d.as_mut().unwrap().scale = [2.0, 3.0];

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    renderer.set_world(&authored).unwrap();

    renderer
        .apply_runtime_snapshot(&test_world(vec![rotated_node]).nodes, &[])
        .unwrap();
    let entity = renderer.app.world.lookup_by_id(id).unwrap();
    let rotated = renderer.app.world.get_component::<Transform2D>(entity).unwrap();
    assert!((rotated.local_rotation() - 0.5).abs() < 1e-6);
    drop(rotated);

    renderer
        .apply_runtime_snapshot(&test_world(vec![scaled_node]).nodes, &[])
        .unwrap();
    let scaled = renderer.app.world.get_component::<Transform2D>(entity).unwrap();
    assert_eq!(scaled.local_scale(), Vector2::new(2.0, 3.0));
}

#[test]
fn runtime_snapshot_updates_3d_position_without_changing_rotation_or_scale() {
    let id = Uuid::new_v4();
    let authored = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let live = test_world(vec![node_3d(id, [4.0, 5.0, 6.0])]);
    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    renderer.set_world(&authored).unwrap();

    renderer.apply_runtime_snapshot(&live.nodes, &[]).unwrap();

    let entity = renderer.app.world.lookup_by_id(id).unwrap();
    let transform = renderer
        .app
        .world
        .get_component::<acacia_ecs::Transform3D>(entity)
        .unwrap();
    assert_eq!(transform.local_position(), Vector3::new(4.0, 5.0, 6.0));
}
