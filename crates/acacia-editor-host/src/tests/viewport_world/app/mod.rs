use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_node::NodeComponentRegistry;

#[test]
fn an_unavailable_gpu_preserves_the_headless_authoring_world() {
    let mut app = build_editor_viewport_app_with_gpu(None);
    assert!(app.world.get_resource::<GpuDevice>().is_none());
    assert!(app.world.get_resource::<NodeComponentRegistry>().is_some());
    assert!(app.world.get_resource::<RenderPipeline>().is_some());
    app.update();
    assert!(app.world.get_resource::<GpuDevice>().is_none());
}

/// The viewports render on the device the editor presents with. The editor
/// opens it on the target's native backend or on wgpu, whichever its user
/// picked at launch, so every shader the editor bakes must carry both.
#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn the_baked_editor_library_holds_every_backend_the_editor_can_open() {
    let native = acacia_gpu::linked_backend(acacia_gpu::GraphicsBackendPreference::Native)
        .expect("the target links its native backend");
    let library = acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
        "ACACIA_EDITOR_SHADER_LIBRARY_PATH"
    )))
    .expect("the editor library is a valid baked artifact");

    assert!(!library.is_empty(), "the editor bakes its shaders");
    for (name, id) in [
        (native.name.as_str(), native.id),
        ("wgpu", acacia_gpu::BackendId::WGPU),
    ] {
        let missing: Vec<_> = library
            .iter()
            .filter(|(_, package)| package.artifact(id).is_none())
            .map(|(key, _)| key.shader.as_str())
            .collect();
        assert!(
            missing.is_empty(),
            "{} of {} baked editor shaders have no {name} artifact, starting with {:?}",
            missing.len(),
            library.len(),
            &missing[..missing.len().min(3)]
        );
    }
}

#[test]
fn editor_viewport_pipeline_routing_is_split_from_app_bootstrap() {
    let app_src = include_str!("../../../viewport_world/app.rs");
    let pipeline_src = include_str!("../../../viewport_world/pipeline.rs");
    let route_call = format!(
        "{}{}",
        "pipeline::route_editor_viewport_features", "_through_composite(&mut app);"
    );
    let route_fn = format!(
        "{}{}",
        "route_editor_viewport_features", "_through_composite("
    );

    assert!(
        app_src.contains(&route_call),
        "editor viewport app bootstrap must delegate pipeline rerouting"
    );
    assert!(
        !app_src.contains(&format!("fn {route_fn}")),
        "editor viewport app bootstrap must not own pipeline rerouting"
    );
    assert!(
        pipeline_src.contains(&format!("pub(super) fn {route_fn}")),
        "editor viewport pipeline module must own pipeline rerouting"
    );
    for marker in [
        "remove_pipeline_features",
        "add_tonemap_feature",
        "add_pipeline_features",
        "add_composite_feature",
    ] {
        assert!(
            pipeline_src.contains(marker),
            "editor viewport pipeline module must own `{marker}` routing"
        );
    }
}

#[cfg(feature = "editor-package-acacia-animation3d")]
#[test]
fn editor_viewport_registers_imported_animation_components() {
    let app = build_editor_viewport_app();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    for name in ["SkeletonRef", "SkinRef", "MorphTargetRef", "Animator3D"] {
        assert!(
            registry.get_by_name(name).is_some(),
            "viewport must preserve imported animation component {name}"
        );
    }
}

#[test]
fn editor_viewport_app_registers_ui_preview_path() {
    let app = build_editor_viewport_app();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "Viewport must preserve UICanvas instead of dropping it as unknown"
    );
    assert!(
        app.world
            .get_resource::<acacia_ui::UiDocumentAssets>()
            .is_some(),
        "Viewport must provide the UI document cache used by UICanvas"
    );
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    assert!(
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::ui_overlay"),
        "Viewport must install the UI overlay render feature"
    );
    assert!(
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::ui_world_space"),
        "Viewport must install the world-space UI render feature"
    );
}

#[test]
fn editor_viewport_renders_ui_after_2d_world_before_composite() {
    let app = build_editor_viewport_app();
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    let world_sprites = pos("acacia::world_sprites");
    let tonemap = pos("acacia::tonemap");
    let sprites = pos("acacia::sprites");
    let world_ui = pos("acacia::ui_world_space");
    let camera_ui = pos("acacia::ui_screen_camera");
    let ui = pos("acacia::ui_overlay");
    let composite = pos("acacia::composite");
    let immediate_depth = pos("acacia::immediate_depth");
    let immediate_overlay = pos("acacia::immediate_overlay");

    assert!(
        world_sprites < tonemap,
        "the sprites a 3D view sees must draw among its meshes before tonemap, got {ids:?}"
    );
    assert!(
        tonemap < sprites,
        "a Camera2D's layer must draw into LDR after tonemap, got {ids:?}"
    );
    assert!(
        sprites < world_ui,
        "world-space UI must draw after 2D world content, got {ids:?}"
    );
    assert!(
        world_ui < camera_ui,
        "camera-space UI must draw after world-space UI, got {ids:?}"
    );
    assert!(
        sprites < camera_ui,
        "camera-space UI must draw after 2D world content, got {ids:?}"
    );
    assert!(
        camera_ui < ui,
        "overlay UI must draw after camera-space UI, got {ids:?}"
    );
    assert!(
        ui < composite,
        "composite must present after UI overlay, got {ids:?}"
    );
    assert!(
        immediate_depth < tonemap,
        "depth-tested immediate draws must run before tonemapping, got {ids:?}"
    );
    assert!(
        composite < immediate_overlay,
        "immediate overlays must run after composite, got {ids:?}"
    );
    assert!(
        pipeline.validate().is_ok(),
        "editor viewport pipeline must satisfy every feature dependency"
    );
}

#[cfg(feature = "editor-package-acacia-video")]
#[test]
fn editor_viewport_installs_video_ui_and_orders_overlays() {
    let app = build_editor_viewport_app();

    #[cfg(feature = "editor-package-acacia-video")]
    assert!(
        app.world
            .get_resource::<acacia_video::VideoState>()
            .is_some(),
        "World View must install video playback state"
    );

    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    let sprites = pos("acacia::sprites");
    let ui = pos("acacia::ui_overlay");
    let composite = pos("acacia::composite");

    assert!(
        sprites < ui,
        "the UI overlay must draw over the 2D world content, got {ids:?}"
    );
    assert!(
        ui < composite,
        "composite must present after the UI overlay, got {ids:?}"
    );
}

#[test]
fn styled_ui_canvas_produces_overlay_draw_entries() {
    let document_id = AssetId::new();
    let mut app = build_editor_viewport_app();

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ui::UICanvas {
            document: Handle::new(document_id),
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    );

    let markup = crate::test_ui_documents::compiled_bytes(
        r#"
        <html>
          <head>
            <style>
              #hud-panel {
                width: 96px;
                height: 48px;
                background-color: #ff0000;
              }
            </style>
          </head>
          <body>
            <panel id="hud-panel"></panel>
          </body>
        </html>
    "#,
    );
    let document = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui::CompiledUiDocument>(document_id, &markup);
    app.world
        .get_component_mut::<acacia_ui::UICanvas>(entity)
        .unwrap()
        .document = document;

    app.update();

    let overlay = app
        .world
        .get_resource::<acacia_ui_paint::UiOverlayDrawList>()
        .unwrap();
    assert_eq!(overlay.entries.len(), 1);
    assert!(
        overlay.entries[0].batch_count > 0,
        "overlay canvas must reference at least one UI batch"
    );

    let draw_list = app
        .world
        .get_resource::<acacia_ui_paint::UiDrawList>()
        .unwrap();
    assert!(
        !draw_list.rect_instances.is_empty(),
        "styled overlay UI must generate visible rect geometry"
    );
}

#[test]
fn styled_screen_camera_ui_canvas_produces_camera_draw_entries() {
    let document_id = AssetId::new();
    let mut app = build_editor_viewport_app();

    let camera = app.world.spawn();
    app.world
        .add_component(camera, acacia_render2d::Camera2D::default());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ui::UICanvas {
            document: Handle::new(document_id),
            mode: acacia_ui::RenderMode::ScreenSpaceCamera,
            scale_mode: acacia_ui::CanvasScaleMode::ScaleWithScreenSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: Some(camera),
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );

    let markup = crate::test_ui_documents::compiled_bytes(
        r#"
        <html>
          <head>
            <style>
              #camera-panel {
                width: 96px;
                height: 48px;
                background-color: #00ff00;
              }
            </style>
          </head>
          <body>
            <panel id="camera-panel"></panel>
          </body>
        </html>
    "#,
    );
    let document = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui::CompiledUiDocument>(document_id, &markup);
    app.world
        .get_component_mut::<acacia_ui::UICanvas>(entity)
        .unwrap()
        .document = document;

    app.update();

    let camera_ui = app
        .world
        .get_resource::<acacia_ui_paint::UiScreenCameraDrawList>()
        .unwrap();
    assert_eq!(camera_ui.entries.len(), 1);
    assert!(
        camera_ui.entries[0].batch_count > 0,
        "screen-camera canvas must reference at least one UI batch"
    );
    assert!(
        !camera_ui.entries[0].depth_test,
        "camera-space UI must preserve DepthTest=false for 2D HUDs"
    );

    let draw_list = app
        .world
        .get_resource::<acacia_ui_paint::UiDrawList>()
        .unwrap();
    assert!(
        !draw_list.rect_instances.is_empty(),
        "styled screen-camera UI must generate visible rect geometry"
    );
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn editor_viewport_registers_render2d_authored_constructor() {
    use acacia_render::config::RenderFeatureConstructorRegistry;

    let app = build_editor_viewport_app();
    let registry = app
        .world
        .get_resource::<RenderFeatureConstructorRegistry>()
        .expect("viewport must install the render-feature constructor registry");
    assert!(
        registry.contains("acacia::sprites"),
        "the editor composes SpriteRenderPrepPlugin, so the 2D authored constructor must be \
         registered explicitly for the Game View to apply an authored 2D renderer"
    );
}

#[test]
fn game_view_applies_authored_bloom_before_tonemap_preserving_editor_routing() {
    use acacia_render::config::{FeatureConfig, PipelineConfig, apply_authored_pipeline};

    let mut app = build_editor_viewport_app();
    let config = PipelineConfig {
        asset_type: Some("AcaciaRendererAsset3D".to_string()),
        rendering_path: None,
        isometric_angle: None,
        features: vec![FeatureConfig {
            id: "acacia::bloom".to_string(),
            enabled: true,
            settings: acacia_binary::Table::new(),
        }],
    };

    apply_authored_pipeline(&mut app.world, &config)
        .expect("authored bloom merges into the editor pipeline");

    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    assert!(
        pos("acacia::bloom") < pos("acacia::tonemap"),
        "authored bloom must draw before tonemap, got {ids:?}"
    );
    assert!(
        ids.contains(&"acacia::composite"),
        "the editor-only composite routing must survive the additive merge, got {ids:?}"
    );
    assert!(
        ids.contains(&"acacia::immediate_overlay"),
        "the editor-only immediate-overlay routing must survive the additive merge, got {ids:?}"
    );
    assert!(
        pipeline.validate().is_ok(),
        "editor viewport pipeline must satisfy every feature dependency after the merge"
    );
}
