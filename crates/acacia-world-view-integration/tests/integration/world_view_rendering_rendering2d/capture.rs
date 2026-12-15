use acacia_core::AssetId;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_test_support::world_view::node_2d;
use acacia_editor_test_support::world_view::test_world;
use acacia_rendering_editor::viewport::{ViewportError, ViewportRenderer};
use uuid::Uuid;

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn startup_stats_decide_as_the_full_walk_does() {
    crate::initialize_editor_registry();
    use acacia_editor_host::render_coordinator::viewport_needs_startup_render;

    let mut renderer = ViewportRenderer::new(32, 32);
    let decides_alike = |renderer: &ViewportRenderer| {
        viewport_needs_startup_render(&renderer.startup_stats())
            == viewport_needs_startup_render(&renderer.debug_stats())
    };
    assert!(decides_alike(&renderer));
    let mut node = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "Sprite".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    node.components
        .insert("SpriteRenderer".into(), acacia_binary::Value::Table(fields));
    renderer.reload_world(&test_world(vec![node])).unwrap();
    let stats = renderer.startup_stats();
    assert_eq!((stats.asset_preload_sprites, stats.asset_failed), (1, 1));
    assert_eq!(
        stats.sprite_renderers, 0,
        "a failed sprite settles the answer before any sprite is walked"
    );
    assert!(decides_alike(&renderer));
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn missing_authored_sprite_cannot_produce_a_successful_background_capture() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(32, 32);
    assert!(renderer.gpu_ready(), "capture requires a GPU adapter");
    let mut node = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    let sprite_id = AssetId::new();
    let mut fields = acacia_binary::Table::new();
    fields.insert("Sprite".into(), acacia_binary::Value::String(sprite_id.to_string()));
    node.components
        .insert("SpriteRenderer".into(), acacia_binary::Value::Table(fields));
    let world = test_world(vec![node]);
    renderer.reload_world(&world).unwrap();
    let stats = renderer.debug_stats();
    assert_eq!(stats.asset_preload_sprites, 1);
    assert_eq!(stats.asset_failed, 1);
    let error = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    let ViewportError::UnresolvedCaptureAssets(status) = &error else {
        panic!("a failed sprite holds the capture back: {error}");
    };
    assert_eq!((status.sprites, status.failed), (1, 1), "{error}");
    assert_eq!(renderer.completed_readbacks, 0);
    assert!(!renderer.has_pending_readback());

    // A viewport without a loader must report the same authored dependency as
    // missing instead of treating the absence of load-state entries as ready.
    renderer.app.world.remove_resource::<acacia_loader::AssetServer>();
    renderer.reload_world(&world).unwrap();
    let error = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    let ViewportError::UnresolvedCaptureAssets(status) = &error else {
        panic!("a sprite without a loader holds the capture back: {error}");
    };
    assert_eq!((status.sprites, status.missing), (1, 1), "{error}");
    assert_eq!(renderer.completed_readbacks, 0);
    assert!(!renderer.has_pending_readback());
}
