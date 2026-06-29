use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_app::{App, MinimalPlugins};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::GpuPlugin;
use acacia_image::{Image, ImageLoader};
use acacia_loader::{AssetLoader, Handle, HandleState, LoadContext};
use acacia_material::{
    Material, MaterialLoader, MaterialStore, PbrMaterialLoader, StylizedMaterialLoader, UnlitPlugin,
};
use acacia_mesh::MeshLoader;
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{expand_project_node_instances, NodeComponentRegistry, NodeFile, NodePlugin};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::{RenderGraphPlugin, RenderPipeline};

pub fn build_editor_viewport_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    app.add_plugin(RenderGraphPlugin);
    app.add_plugin(GpuPlugin);
    app.add_plugin(UnlitPlugin);
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(acacia_render2d::SpritePlugin);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(acacia_physics2d::Physics2DPlugin);
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(acacia_render2d::SpriteRenderPlugin);
    // In-world video: registers the `VideoPlayer` component/descriptor and the
    // world system that decodes clips into runtime textures (driving a mesh
    // material, an API texture, or the cutscene resource). Data-only here — the
    // render-graph splice is `VideoCutsceneRenderPlugin` below.
    #[cfg(feature = "editor-package-acacia-video")]
    app.add_plugin(acacia_video::VideoPlugin);
    route_editor_viewport_features_through_composite(&mut app);
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(acacia_ui::UiPlugin);
    // After UiPlugin so the fullscreen cutscene splices at the `ui_overlay` slot
    // (tonemap -> 2D -> video_cutscene -> ui_overlay -> composite): the cutscene
    // draws over the scene but under the editor UI overlay.
    #[cfg(feature = "editor-package-acacia-video")]
    app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

fn route_editor_viewport_features_through_composite(app: &mut App) {
    let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() else {
        return;
    };
    #[cfg(feature = "editor-package-acacia-render2d")]
    assert!(
        pipeline.remove_feature("acacia::tilemap"),
        "editor viewport pipeline must contain tilemap rendering"
    );
    #[cfg(feature = "editor-package-acacia-render2d")]
    assert!(
        pipeline.remove_feature("acacia::render2d"),
        "editor viewport pipeline must contain sprite rendering"
    );
    assert!(
        pipeline.remove_feature("acacia::tonemap"),
        "editor viewport pipeline must contain tonemap"
    );
    assert!(
        pipeline.remove_feature("acacia::composite"),
        "editor viewport pipeline must contain composite"
    );

    pipeline.add_feature(Box::new(acacia_material::TonemapFeature::new()));
    #[cfg(feature = "editor-package-acacia-render2d")]
    pipeline.add_feature(Box::new(acacia_tilemap::TilemapRenderFeature::with_target(
        "ldr",
    )));
    #[cfg(feature = "editor-package-acacia-render2d")]
    pipeline.add_feature(Box::new(acacia_render2d::SpriteRenderFeature::with_target(
        "ldr",
    )));
    #[cfg(feature = "editor-package-acacia-ui")]
    pipeline.add_feature(Box::new(acacia_ui_paint::UiWorldSpaceFeature));
    #[cfg(feature = "editor-package-acacia-ui")]
    pipeline.add_feature(Box::new(acacia_ui_paint::UiScreenCameraFeature));
    pipeline.add_feature(Box::new(acacia_material::CompositeFeature));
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

pub fn hydrate_mesh_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let pending: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MeshFilter>()
        .iter()
        .filter_map(|(entity, filter)| {
            let id = filter.mesh.id();
            if id == AssetId::NIL || filter.mesh.get().is_some() {
                None
            } else {
                Some((*entity, id))
            }
        })
        .collect();

    let loader = MeshLoader;
    let mut loaded = 0;
    for (entity, asset_id) in pending {
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let mesh = match loader.load(&bytes, &mut ctx) {
            Ok(mesh) => mesh,
            Err(_) => continue,
        };
        if let Some(filter) = world.get_component::<MeshFilter>(entity) {
            filter.mesh.set_loading();
            if filter.mesh.set_loaded(mesh) {
                loaded += 1;
            }
        }
    }
    loaded
}

#[cfg(feature = "editor-package-acacia-ui")]
pub fn hydrate_ui_document_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let pending: HashSet<AssetId> = world
        .iter_all_instances::<acacia_ui::UICanvas>()
        .iter()
        .filter_map(|(_entity, canvas)| {
            let id = canvas.document.id();
            if id == AssetId::NIL {
                None
            } else {
                Some(id)
            }
        })
        .collect();

    if pending.is_empty() {
        return 0;
    }

    let mut loaded = 0;
    let loader = acacia_ui::UIDocumentLoader;
    for asset_id in pending {
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let document = match loader.load(&bytes, &mut ctx) {
            Ok(document) => document,
            Err(_) => continue,
        };
        let Some(assets) = world.get_resource_mut::<acacia_ui::UiDocumentAssets>() else {
            continue;
        };
        assets.insert(asset_id, document.clone());
        let handles: Vec<_> = world
            .iter_all_instances::<acacia_ui::UICanvas>()
            .iter()
            .filter_map(|(_entity, canvas)| {
                (canvas.document.id() == asset_id).then(|| canvas.document.clone())
            })
            .collect();
        for handle in handles {
            match handle.state() {
                HandleState::Loaded => {
                    handle.reload_with(document.clone());
                }
                HandleState::Loading => {
                    handle.set_loaded(document.clone());
                }
                HandleState::NotLoaded => {
                    handle.set_loading();
                    handle.set_loaded(document.clone());
                }
                HandleState::Failed | HandleState::Missing => {}
            }
        }
        loaded += 1;
    }
    loaded
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub fn hydrate_ui_document_assets(
    _world: &mut World,
    _resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    0
}

/// The viewport's material equivalent of [`hydrate_mesh_assets`].
///
/// `sync_referenced_material_assets` only resolves materials through the
/// `AssetServer` catalog, which exists exclusively in built runtime data. A
/// fresh project has no catalog, so its materials never reach the viewport's
/// `MaterialStore` and every referenced material is skipped each frame. This
/// loads `.acaciadata` material bytes directly into the store, routing by the
/// `type = "..."` header so draw-list collection picks the right pass — the
/// same way meshes hydrate straight from the import cache.
///
/// `resolve` returns the raw `.acaciadata` bytes for a material id (the shell
/// tries the import cache, then the project's `assets.registry` source path).
/// Materials already present in the store are left untouched.
///
/// `resolve_texture` returns the raw texture bytes for a referenced texture id
/// (the shell tries the `.tex` import cache, then `.bin`, then the source image
/// named by `assets.registry`). It is used to hydrate each freshly inserted
/// material's texture dependencies so the renderer binds real textures instead
/// of the white fallback.
pub fn hydrate_material_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
    resolve_texture: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let already_loaded = |world: &mut World, id: AssetId| {
        world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(MaterialId(id)))
    };

    let pending: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MeshRenderer>()
        .iter()
        .filter_map(|(entity, renderer)| {
            let id = renderer.material.0;
            if id == AssetId::NIL {
                None
            } else {
                Some((*entity, id))
            }
        })
        .collect();

    let mut loaded = 0;
    for (_entity, asset_id) in pending {
        if already_loaded(world, asset_id) {
            continue;
        }
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        if let Some(dependencies) = insert_material_from_bytes(world, asset_id, &bytes) {
            loaded += 1;
            hydrate_material_textures(world, asset_id, &dependencies, &resolve_texture);
        }
    }
    loaded
}

/// Decode each of `dependencies` once and load the resulting [`Image`] onto the
/// matching texture handles stored inside the material `material_id` holds in
/// the `MaterialStore`.
///
/// Each material loader constructs its own `Arc`-backed `Handle` per slot, so
/// the same texture id can appear behind several distinct handles. `set_loaded`
/// must be called on the very handle instance the material stores — calling it
/// on a fresh `Handle::new(id)` would not affect the rendered material — so this
/// walks the six texture accessor slots and loads each `Some(handle)` whose id
/// matches and which is not already loaded. Bytes are decoded at most once per
/// id (cached) and cloned per handle. Missing or undecodable textures leave the
/// handle unloaded; the bind-group builder keeps the white fallback for those.
fn hydrate_material_textures(
    world: &mut World,
    material_id: AssetId,
    dependencies: &[AssetId],
    resolve_texture: impl Fn(AssetId) -> Option<Vec<u8>>,
) {
    if dependencies.is_empty() {
        return;
    }
    let Some(store) = world.get_resource::<MaterialStore>() else {
        return;
    };
    let Some(material) = store.material(MaterialId(material_id)) else {
        return;
    };

    // Collect the handles that still need an image, keyed so we only decode each
    // referenced texture once even when it fills several slots.
    let mut decoded: HashMap<AssetId, Option<Image>> = HashMap::new();
    for handle in material_texture_handles(material).into_iter().flatten() {
        let id = handle.id();
        if id == AssetId::NIL || !dependencies.contains(&id) || handle.get().is_some() {
            continue;
        }
        let image = decoded
            .entry(id)
            .or_insert_with(|| decode_texture(id, &resolve_texture));
        let Some(image) = image.as_ref() else {
            continue;
        };
        // `set_loading` only succeeds from `NotLoaded`; both transitions return
        // false benignly when another slot already advanced this handle.
        handle.set_loading();
        handle.set_loaded(image.clone());
    }
}

/// Resolve and decode a single texture id into an [`Image`], or `None` when the
/// bytes are missing or fail to decode. `ImageLoader` accepts both the engine's
/// `ATEX` container (the `.tex` import cache) and raw source images (PNG, JPEG,
/// ...) named by `assets.registry`, so a single decode path covers both.
fn decode_texture(
    id: AssetId,
    resolve_texture: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> Option<Image> {
    let bytes = resolve_texture(id)?;
    let mut ctx = LoadContext::new(id);
    match ImageLoader.load(&bytes, &mut ctx) {
        Ok(image) => Some(image),
        Err(err) => {
            tracing::debug!(texture = %id, %err, "editor viewport: texture decode failed");
            None
        }
    }
}

/// The six optional texture handles a material can carry, in slot order.
fn material_texture_handles(material: &dyn Material) -> [Option<&Handle<Image>>; 6] {
    [
        material.base_texture(),
        material.normal_texture(),
        material.metallic_roughness_texture(),
        material.occlusion_texture(),
        material.emissive_texture(),
        material.alpha_texture(),
    ]
}

/// Parse the `type = "..."` header from `.acaciadata` bytes, load the matching
/// material variant, and insert it into the world's `MaterialStore` under
/// `asset_id`. Returns the texture dependencies the loader recorded (the ids of
/// every referenced texture), or `None` when no material was inserted.
///
/// The returned dependencies are hydrated by [`hydrate_material_textures`] so
/// the material's texture handles carry real images. Untextured materials (the
/// scaffold default) return an empty dependency list and render unchanged.
fn insert_material_from_bytes(
    world: &mut World,
    asset_id: AssetId,
    bytes: &[u8],
) -> Option<Vec<AssetId>> {
    let store = world.get_resource_mut::<MaterialStore>()?;
    let material_id = MaterialId(asset_id);
    let mut ctx = LoadContext::new(asset_id);
    let inserted = match material_type_header(bytes).as_deref() {
        Some("acacia.material.pbr") => match PbrMaterialLoader.load(bytes, &mut ctx) {
            Ok(material) => {
                store.insert(material_id, material);
                true
            }
            Err(_) => false,
        },
        Some("acacia.material.stylized") => match StylizedMaterialLoader.load(bytes, &mut ctx) {
            Ok(material) => {
                store.insert(material_id, material);
                true
            }
            Err(_) => false,
        },
        // Unlit is the default route, covering the `acacia.material.unlit`
        // header and any material without an explicit type.
        _ => match MaterialLoader.load(bytes, &mut ctx) {
            Ok(material) => {
                store.insert(material_id, material);
                true
            }
            Err(_) => false,
        },
    };
    inserted.then(|| ctx.dependencies)
}

/// Read the `type` envelope key from `.acaciadata` material bytes. Returns
/// `None` when the bytes are not UTF-8, not valid TOML, or carry no `type`.
fn material_type_header(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let table: toml::Table = toml::from_str(text).ok()?;
    table
        .get("type")
        .and_then(|value| value.as_str())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_image::ImageFormat;
    use acacia_render::components::MeshRenderer;

    /// A minimal world carrying a `MaterialStore` resource and a single
    /// `MeshRenderer` pointing at `material_id`, enough for
    /// `hydrate_material_assets` to find one pending material.
    fn world_with_material_renderer(material_id: AssetId) -> World {
        let mut world = World::new();
        world.register_component::<MeshRenderer>("MeshRenderer3D");
        world.insert_resource(MaterialStore::new());
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshRenderer {
                material: MaterialId(material_id),
                ..Default::default()
            },
        );
        world
    }

    /// A PBR material `.acaciadata` whose albedo slot references `texture_id`.
    fn pbr_material_with_albedo(texture_id: AssetId) -> Vec<u8> {
        format!(
            "type = \"acacia.material.pbr\"\n\n\
             base_color = [1.0, 1.0, 1.0, 1.0]\n\
             albedo_texture = \"{texture_id}\"\n"
        )
        .into_bytes()
    }

    /// Encode a 1x1 RGBA8 single-mip ATEX container (the `.tex` import-cache
    /// shape) with the given pixel.
    fn atex_1x1(pixel: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"ATEX");
        bytes.extend_from_slice(&2u32.to_le_bytes()); // version
        bytes.extend_from_slice(&1u32.to_le_bytes()); // width
        bytes.extend_from_slice(&1u32.to_le_bytes()); // height
        bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes()); // mip count
        bytes.extend_from_slice(&4u32.to_le_bytes()); // mip 0 length
        bytes.extend_from_slice(&pixel);
        bytes
    }

    /// Encode a 1x1 RGBA PNG, the raw-source shape `assets.registry` points at.
    fn png_1x1(pixel: [u8; 4]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba(pixel));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    /// Fetch the albedo (`base_texture`) handle's id-and-loaded state from the
    /// material stored under `material_id`.
    fn base_texture_loaded(world: &World, material_id: AssetId) -> bool {
        let store = world.get_resource::<MaterialStore>().unwrap();
        let material = store.material(MaterialId(material_id)).unwrap();
        material
            .base_texture()
            .map(|handle| handle.get().is_some())
            .unwrap_or(false)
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

    #[test]
    fn hydrates_albedo_texture_from_the_tex_cache() {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let tex_bytes = atex_1x1([10, 20, 30, 255]);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| tex_bytes.clone()),
        );

        assert_eq!(loaded, 1, "the material should hydrate");
        assert!(
            base_texture_loaded(&world, material_id),
            "the albedo handle should carry the decoded ATEX image"
        );
        let store = world.get_resource::<MaterialStore>().unwrap();
        let image = store
            .material(MaterialId(material_id))
            .unwrap()
            .base_texture()
            .unwrap()
            .get()
            .unwrap();
        assert_eq!((image.width, image.height), (1, 1));
        assert_eq!(image.data, vec![10, 20, 30, 255]);
    }

    #[test]
    fn hydrates_albedo_texture_from_a_raw_png_source() {
        // The registry/source fallback hands the same loader a raw PNG, which
        // `ImageLoader` decodes through `image::load_from_memory`.
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let png_bytes = png_1x1([200, 100, 50, 255]);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| png_bytes.clone()),
        );

        assert_eq!(loaded, 1);
        assert!(
            base_texture_loaded(&world, material_id),
            "the albedo handle should carry the decoded PNG image"
        );
        let store = world.get_resource::<MaterialStore>().unwrap();
        let image = store
            .material(MaterialId(material_id))
            .unwrap()
            .base_texture()
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(image.data, vec![200, 100, 50, 255]);
    }

    #[test]
    fn texture_hydration_is_idempotent() {
        // The material hydrates on the first pass; a second pass finds it
        // already in the store and skips it, leaving the texture loaded. Once
        // the material is present the texture resolver is never consulted again,
        // so a panicking resolver proves the second pass does no texture work.
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let tex_bytes = atex_1x1([1, 2, 3, 255]);
        let mut world = world_with_material_renderer(material_id);

        let first = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| tex_bytes.clone()),
        );
        assert_eq!(first, 1);
        assert!(base_texture_loaded(&world, material_id));

        let second = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |_| panic!("texture resolver must not run once the material is loaded"),
        );
        assert_eq!(second, 0, "an already-loaded material is skipped");
        assert!(
            base_texture_loaded(&world, material_id),
            "the texture stays loaded across passes"
        );
    }

    #[test]
    fn missing_texture_leaves_the_handle_unloaded() {
        // The material itself still hydrates, but its texture is unresolvable;
        // the handle must stay unloaded (the renderer keeps the white fallback)
        // without erroring.
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |_| None,
        );

        assert_eq!(loaded, 1, "the material still hydrates");
        assert!(
            !base_texture_loaded(&world, material_id),
            "an unresolved texture leaves its handle unloaded"
        );
    }

    #[test]
    fn untextured_material_hydrates_without_textures() {
        // The scaffold default carries no texture deps; hydration succeeds and
        // touches no texture resolver.
        let material_id = AssetId::new();
        let material_bytes =
            b"type = \"acacia.material.unlit\"\n\nbase_color = [1.0, 1.0, 1.0, 1.0]\n".to_vec();
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |_| panic!("an untextured material must not resolve any texture"),
        );

        assert_eq!(loaded, 1);
        let store = world.get_resource::<MaterialStore>().unwrap();
        assert!(store.contains(MaterialId(material_id)));
    }
}
