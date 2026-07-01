use std::path::Path;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_app::{App, MinimalPlugins};
use acacia_ecs::GlobalTransform3D;
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{expand_project_node_instances, NodeComponentRegistry, NodeFile, NodePlugin};
use acacia_render::RenderPipeline;

#[path = "viewport_world/assets.rs"]
mod assets;
#[path = "viewport_world/pipeline.rs"]
mod pipeline;

#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport_world/render2d.rs"]
mod render2d;
#[path = "viewport_world/render3d.rs"]
mod render3d;
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport_world/tilemap.rs"]
mod tilemap;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "viewport_world/ui.rs"]
mod ui;
#[cfg(feature = "editor-package-acacia-video")]
#[path = "viewport_world/video.rs"]
mod video;

pub use assets::{hydrate_material_assets, hydrate_mesh_assets};
#[cfg(feature = "editor-package-acacia-ui")]
pub use ui::hydrate_ui_document_assets;

pub fn build_editor_viewport_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    render3d::add_plugins(&mut app);
    #[cfg(feature = "editor-package-acacia-render2d")]
    render2d::add_plugins(&mut app);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(acacia_physics2d::Physics2DPlugin);
    #[cfg(feature = "editor-package-acacia-render2d")]
    tilemap::add_plugins(&mut app);
    // In-world video: registers the `VideoPlayer` component/descriptor and the
    // world system that decodes clips into runtime textures (driving a mesh
    // material, an API texture, or the cutscene resource). Data-only here — the
    // render-graph splice is `VideoCutsceneRenderPlugin` below.
    #[cfg(feature = "editor-package-acacia-video")]
    video::add_world_plugin(&mut app);
    route_editor_viewport_features_through_composite(&mut app);
    #[cfg(feature = "editor-package-acacia-ui")]
    ui::add_plugins(&mut app);
    // After UiPlugin so the fullscreen cutscene splices at the `ui_overlay` slot
    // (tonemap -> 2D -> video_cutscene -> ui_overlay -> composite): the cutscene
    // draws over the scene but under the editor UI overlay.
    #[cfg(feature = "editor-package-acacia-video")]
    video::add_cutscene_render_plugin(&mut app);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

fn route_editor_viewport_features_through_composite(app: &mut App) {
    let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() else {
        return;
    };
    let mut pipeline = pipeline::EditorViewportPipeline::new(pipeline);
    #[cfg(feature = "editor-package-acacia-render2d")]
    tilemap::remove_pipeline_features(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-render2d")]
    render2d::remove_pipeline_features(&mut pipeline);
    render3d::remove_pipeline_features(&mut pipeline);

    render3d::add_tonemap_feature(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-render2d")]
    tilemap::add_pipeline_features(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-render2d")]
    render2d::add_pipeline_features(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-ui")]
    ui::add_pipeline_features(&mut pipeline);
    render3d::add_composite_feature(&mut pipeline);
}

pub fn canonicalize_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let mut warnings = Vec::new();
    let mut out = node_file.clone();
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            let descriptor = registry.get_by_name(name).or_else(|| {
                DescriptorKey::new(name.clone())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            });
            match descriptor {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => warnings.push(format!(
                            "Skipped component '{name}' on '{}': {err}",
                            node.name
                        )),
                    }
                }
                None => warnings.push(format!(
                    "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                    node.name
                )),
            }
        }
        node.components = canonical;

        if !keep_scripts && !node.scripts.is_empty() {
            warnings.push(format!(
                "Scripts on '{}' are not executed in the Viewport.",
                node.name
            ));
            node.scripts = toml::Table::new();
        }
    }
    (out, warnings)
}

pub fn canonicalize_project_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<String>), String> {
    let (expanded, metas) = expand_project_node_instances(node_file.clone(), project_root)
        .map_err(|err| format!("node instance expansion failed: {err}"))?;
    let (out, mut warnings) = canonicalize_node_file(&expanded, registry, keep_scripts);
    for meta in metas {
        warnings.extend(meta.warnings);
    }
    Ok((out, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::Handle;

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
        let tilemap = pos("acacia::tilemap");
        let sprite = pos("acacia::render2d");
        let world_ui = pos("acacia::ui_world_space");
        let camera_ui = pos("acacia::ui_screen_camera");
        let ui = pos("acacia::ui_overlay");
        let composite = pos("acacia::composite");

        assert!(
            tonemap < tilemap,
            "tilemap must draw into LDR after tonemap, got {ids:?}"
        );
        assert!(
            tonemap < sprite,
            "sprite must draw into LDR after tonemap, got {ids:?}"
        );
        assert!(
            tilemap < world_ui && sprite < world_ui,
            "world-space UI must draw after 2D world content, got {ids:?}"
        );
        assert!(
            world_ui < camera_ui,
            "camera-space UI must draw after world-space UI, got {ids:?}"
        );
        assert!(
            tilemap < camera_ui && sprite < camera_ui,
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
    }

    #[test]
    fn editor_viewport_registers_video_player_and_splices_cutscene() {
        let app = build_editor_viewport_app();

        // The VideoPlayer authoring component must be registered so a scene
        // carrying one is not dropped as an unknown component in World View.
        let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
        assert!(
            registry.get_by_name("VideoPlayer").is_some(),
            "World View must register VideoPlayer so video scenes round-trip"
        );

        // The cutscene pass must splice into the editor composite chain after the
        // 2D world content and before the UI overlay (so UI draws on top), and
        // before composite presents.
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
        let pos = |id: &str| {
            ids.iter()
                .position(|feature_id| *feature_id == id)
                .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
        };

        let tilemap = pos("acacia::tilemap");
        let sprite = pos("acacia::render2d");
        let cutscene = pos("acacia::video_cutscene");
        let ui = pos("acacia::ui_overlay");
        let composite = pos("acacia::composite");

        assert!(
            tilemap < cutscene && sprite < cutscene,
            "cutscene must draw over the 2D world content, got {ids:?}"
        );
        assert!(
            cutscene < ui,
            "cutscene must draw under the UI overlay, got {ids:?}"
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
}
