use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::scene_view2d::capture_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::no_post_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::scene_pixel;
use acacia_rendering_editor::viewport::test_support::scene_view2d::square_and_background;
use acacia_rendering_editor::viewport::test_support::scene_view2d::write_manifest;

#[test]
fn a_2d_only_project_without_post_keeps_its_background_as_its_sprite_colour() {
    crate::initialize_editor_registry();
    let Some((square, background)) = square_and_background(&["acacia-rendering2d"]) else {
        return;
    };
    assert_eq!(
        square,
        [0, 255, 0, 255],
        "the scene sprite must match the player colour"
    );
    assert_eq!(
        background, square,
        "a project without post must show the same authored colour in its background and sprite"
    );
}

#[test]
fn a_no_post_scene_view_keeps_authored_renderer_flags_in_either_setup_order() {
    crate::initialize_editor_registry();
    use acacia_render::config::{AcaciaRenderFeatureConfig, AcaciaRendererConfig};
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-rendering2d"]);
    let config = AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer2DAsset".into()),
        rendering_path: None,
        settings: acacia_binary::Table::from([("isometric_angle".to_owned(), acacia_binary::Value::Float(30.0))]),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::sprites".into(),
            enabled: false,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };
    let id = acacia_core::AssetId::from_stable_name("no-post-2d-renderer");
    let manifest = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id,
            pipeline: config.to_binary().unwrap(),
        }],
        defaults: vec![id],
        quality_levels: Vec::new(),
    };
    for config_first in [false, true] {
        let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
        if config_first {
            renderer.apply_authored_renderer(&manifest).unwrap();
        }
        renderer.set_project_root(project.path().to_path_buf());
        if !config_first {
            renderer.apply_authored_renderer(&manifest).unwrap();
        }
        let renderers = renderer.app.world.resource::<acacia_render::CameraRenderers>();
        let pipeline = renderers
            .kind_renderer(acacia_render::CameraSourceKind::Camera2D)
            .unwrap();
        let sprites = pipeline
            .feature_info()
            .into_iter()
            .find(|entry| entry.id == "acacia::sprites")
            .unwrap();
        assert!(!sprites.enabled, "the direct kind must retain authored participation");
    }
}

#[test]
fn a_no_post_scene_view_draws_world_debug_overlays() {
    crate::initialize_editor_registry();
    let Some((_project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    renderer
        .app
        .add_exclusive_system_to_set(acacia_ecs::Phase::PreRender, "Test2DOverlay", |world| {
            let mut gizmos = world.resource_mut::<acacia_gizmos::Gizmos2D>();
            let mut overlay = gizmos.with_depth_mode(acacia_gizmos::GizmoDepthMode::Overlay);
            overlay.triangle(
                glam::Vec2::new(-0.2, -0.2),
                glam::Vec2::new(-0.1, -0.2),
                glam::Vec2::new(-0.15, -0.1),
                acacia_core::Color::new(1.0, 1.0, 0.0, 1.0),
            );
        });
    renderer.app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "Test2DOverlay",
        acacia_gizmos::COLLECT_GIZMOS_SET,
    );
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        scene_pixel(&pixels, 17, 47),
        [255, 255, 0, 255],
        "the direct scene view must retain debug overlays"
    );
}

#[test]
fn a_2d_view_draws_extension_gizmos_over_sprites() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let yellow = [1.0, 1.0, 0.0, 1.0];
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 50;
    // Sprite spans x 40..56, y 8..24 (world x 0.08..0.24, y 0.08..0.24).
    renderer.set_extension_gizmos(vec![acacia_editor_protocol::viewport::GizmoShape::Line {
        from: [0.08, 0.16, 0.0],
        to: [0.24, 0.16, 0.0],
        color: yellow,
    }]);

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_px = scene_pixel(&direct_pixels, 48, 16);
    assert!(
        is_yellow(direct_px),
        "direct 2D-only project must draw extension gizmo over sprite at (48, 16), got {direct_px:?}"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_px = scene_pixel(&mixed_pixels, 48, 16);
    assert!(
        is_yellow(mixed_px),
        "mixed 2D+3D project in 2D view must draw extension gizmo over sprite at (48, 16), got {mixed_px:?}"
    );
}

#[test]
fn a_2d_view_draws_non_overlay_tool_shapes_over_sprites() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let yellow = [1.0, 1.0, 0.0, 1.0];
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 50;
    // Sprite spans x 40..56, y 8..24 (world x 0.08..0.24, y 0.08..0.24).
    renderer.set_tool_shapes(vec![acacia_editor_protocol::viewport::ToolShape::Line {
        from: [0.08, 0.16, 0.0],
        to: [0.24, 0.16, 0.0],
        color: yellow,
        overlay: false,
    }]);

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_px = scene_pixel(&direct_pixels, 48, 16);
    assert!(
        is_yellow(direct_px),
        "direct 2D-only project must draw non-overlay tool shape over sprite at (48, 16), got {direct_px:?}"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_px = scene_pixel(&mixed_pixels, 48, 16);
    assert!(
        is_yellow(mixed_px),
        "mixed 2D+3D project in 2D view must draw non-overlay tool shape over sprite at (48, 16), got {mixed_px:?}"
    );
}
