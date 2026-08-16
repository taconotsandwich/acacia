use acacia_app::{App, MinimalPlugins};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, GpuPlugin};
use acacia_node::NodePlugin;
#[cfg(test)]
use acacia_render::RenderPipeline;
#[cfg(feature = "editor-package-acacia-rendering")]
use std::sync::Arc;

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::render2d;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::tilemap;
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui;
#[cfg(feature = "editor-package-acacia-video")]
use super::video;
use super::{pipeline, render3d};

#[cfg(feature = "editor-package-acacia-rendering")]
pub(crate) fn create_editor_gpu() -> Result<GpuDevice, acacia_gpu::GpuError> {
    let config = acacia_gpu::adapter::graphics_config_from_adapter_env()?;
    let device = GpuDevice::new_with_backend_factory(
        None,
        &config,
        "wgpu",
        Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )?;
    acacia_gpu::adapter::validate_gpu_adapter(device, config.adapter.software)
}

#[cfg(test)]
pub fn build_editor_viewport_app() -> App {
    build_editor_viewport_app_with_gpu(shared_test_gpu())
}

#[cfg(test)]
pub(crate) fn shared_test_gpu() -> Option<GpuDevice> {
    static GPU: acacia_gpu_test_support::GpuTestHarness =
        acacia_gpu_test_support::GpuTestHarness::new();
    GPU.get_or_probe(create_editor_gpu)
}

pub fn build_editor_viewport_app_with_gpu(gpu: Option<GpuDevice>) -> App {
    let mut app = App::new();
    if let Some(gpu) = gpu {
        GpuPlugin::insert_device(&mut app, gpu);
    }
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    #[cfg(feature = "editor-package-acacia-rendering")]
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_SHADER_LIBRARY_PATH"
        )))
        .expect("editor shader library must be a valid baked artifact"),
    )));
    render3d::add_plugins(&mut app);
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    app.add_plugin(acacia_animation3d::AnimationPlugin3D);
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        not(feature = "editor-package-acacia-rendering3d")
    ))]
    app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    render2d::add_plugins(&mut app);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    super::navigation::add_plugin(&mut app);
    #[cfg(feature = "editor-package-acacia-tilemap")]
    tilemap::add_plugins(&mut app);
    // Video playback for UI documents rendered in the World View.
    #[cfg(feature = "editor-package-acacia-video")]
    video::add_ui_plugin(&mut app);
    pipeline::route_editor_viewport_features_through_composite(&mut app);
    #[cfg(feature = "editor-package-acacia-ui")]
    ui::add_plugins(&mut app);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_node::NodeComponentRegistry;

    #[cfg(feature = "editor-package-acacia-ui")]
    use super::super::ui::hydrate_ui_document_assets;

    #[test]
    fn editor_viewport_pipeline_routing_is_split_from_app_bootstrap() {
        let app_src = include_str!("app.rs");
        let pipeline_src = include_str!("pipeline.rs");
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

        let tonemap = pos("acacia::tonemap");
        let render2d = pos("acacia::render2d");
        let world_ui = pos("acacia::ui_world_space");
        let camera_ui = pos("acacia::ui_screen_camera");
        let ui = pos("acacia::ui_overlay");
        let composite = pos("acacia::composite");
        let immediate_depth = pos("acacia::immediate_depth");
        let immediate_overlay = pos("acacia::immediate_overlay");

        assert!(
            tonemap < render2d,
            "2D world must draw into LDR after tonemap, got {ids:?}"
        );
        assert!(
            render2d < world_ui,
            "world-space UI must draw after 2D world content, got {ids:?}"
        );
        assert!(
            world_ui < camera_ui,
            "camera-space UI must draw after world-space UI, got {ids:?}"
        );
        assert!(
            render2d < camera_ui,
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

    #[test]
    fn editor_viewport_installs_video_ui_and_orders_overlays() {
        let app = build_editor_viewport_app();

        assert!(
            app.world
                .get_resource::<acacia_video::VideoState>()
                .is_some(),
            "World View must install video playback state"
        );
        assert!(
            app.world
                .get_resource::<acacia_video::UiVideoStreams>()
                .is_some(),
            "World View must install UI video stream state"
        );

        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
        let pos = |id: &str| {
            ids.iter()
                .position(|feature_id| *feature_id == id)
                .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
        };

        let render2d = pos("acacia::render2d");
        let ui = pos("acacia::ui_overlay");
        let composite = pos("acacia::composite");

        assert!(
            render2d < ui,
            "the UI overlay must draw over the 2D world content, got {ids:?}"
        );
        assert!(
            ui < composite,
            "composite must present after the UI overlay, got {ids:?}"
        );
    }

    #[test]
    fn hydrates_ui_document_assets_from_html_bytes() {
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

        let markup = b"<html><body><label>Hello</label></body></html>".to_vec();
        let loaded = hydrate_ui_document_assets(&mut app.world, |id| {
            (id == document_id).then(|| markup.clone())
        });

        assert_eq!(loaded, 1);
        let assets = app
            .world
            .get_resource::<acacia_ui::UiDocumentAssets>()
            .unwrap();
        assert!(
            assets.get(document_id).is_some(),
            "the UI sync system should be able to resolve the document from the cache"
        );
    }

    #[test]
    fn source_ui_document_replaces_loaded_catalog_handle() {
        let document_id = AssetId::new();
        let mut app = build_editor_viewport_app();
        let handle = Handle::new(document_id);
        handle.set_loading();
        handle.set_loaded(acacia_ui::parse_ui_document(
            r#"<html><body><div id="state">catalog</div></body></html>"#,
        ));

        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            acacia_ui::UICanvas {
                document: handle.clone(),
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

        let source = br#"<html><body><div id="state">source</div></body></html>"#.to_vec();
        let loaded = hydrate_ui_document_assets(&mut app.world, |id| {
            (id == document_id).then(|| source.clone())
        });

        assert_eq!(loaded, 1);
        let document = handle.get().expect("source document should replace handle");
        let state = document
            .dom
            .query_selector("#state")
            .expect("state element");
        assert_eq!(
            document.dom.node(state).text_content.as_deref(),
            Some("source")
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

        let markup = br#"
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
        "#
        .to_vec();
        assert_eq!(
            hydrate_ui_document_assets(&mut app.world, |id| {
                (id == document_id).then(|| markup.clone())
            }),
            1
        );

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

        let markup = br#"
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
        "#
        .to_vec();
        assert_eq!(
            hydrate_ui_document_assets(&mut app.world, |id| {
                (id == document_id).then(|| markup.clone())
            }),
            1
        );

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
            registry.contains("acacia::render2d"),
            "the editor composes SpriteRenderPrepPlugin, so the 2D authored constructor must be \
             registered explicitly for the Game View to apply an authored 2D renderer"
        );
    }

    #[test]
    fn game_view_applies_authored_bloom_before_tonemap_preserving_editor_routing() {
        use acacia_render::config::{
            apply_authored_pipeline, FeatureConfig, PipelineConfig, RenderTargetConfig,
        };

        let mut app = build_editor_viewport_app();
        let config = PipelineConfig {
            asset_type: Some("AcaciaRendererAsset3D".to_string()),
            rendering_path: None,
            render_target: RenderTargetConfig::default(),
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
}
