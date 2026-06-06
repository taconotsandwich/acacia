//! Headless scene-preview helpers shared by the editor's offscreen screenshot
//! route (`acacia-editor-runtime`) and the live editor viewport
//! (`acacia-editor-shell`).
//!
//! Loading an authored scene for *preview* — a screenshot or the editor
//! viewport — is distinct from loading it for *play*: scripts are dropped, and
//! meshes that have not been imported yet are stood in with a placeholder cube so
//! the frame shows scene structure rather than nothing. Both consumers must agree
//! on that behavior, so it lives here once rather than being duplicated.

use acacia_api_desc::DescriptorId;
use acacia_app::{App, MinimalPlugins};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::GpuPlugin;
use acacia_loader::{AssetLoader, Handle, LoadContext};
use acacia_material::{MaterialStore, UnlitMaterial, UnlitPlugin};
use acacia_mesh::{cube_mesh, Mesh, MeshLoader};
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{NodeComponentRegistry, NodeFile, NodePlugin};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::RenderGraphPlugin;

/// Build a windowless render-capable [`App`] for offscreen scene preview: the
/// node runtime plus the offscreen render stack (render graph, GPU device +
/// stores, unlit pipeline). No window/surface — frames render to a texture and
/// are read back. This is the plugin set both the editor's headless screenshot
/// route and the live viewport render against.
pub fn build_scene_preview_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    // RenderGraph resource + Camera3D/MeshFilter/MeshRenderer descriptors + the
    // transform-propagation system the renderer reads from.
    app.add_plugin(RenderGraphPlugin);
    // GpuDevice + TextureStore/BufferStore/... (no surface needed).
    app.add_plugin(GpuPlugin);
    // RenderPipeline + render_pipeline_system in Phase::Render.
    app.add_plugin(UnlitPlugin);
    // GlobalTransform3D is not auto-registered by the plugins above; the renderer
    // reads world-space transforms from it (registration is idempotent if a
    // plugin already did it).
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

/// Rewrite an authoring [`NodeFile`] so its component tables are keyed by
/// descriptor id (the canonical form `load_node_file_into_world` consumes).
///
/// The editor stores components keyed by type name with plain field tables; the
/// loader stores them keyed by descriptor id with an encoded payload. For each
/// named component we look up its descriptor in the live `registry` and
/// re-encode. Components whose key already parses as a descriptor id are passed
/// through (the scene is already canonical). Unknown component names — those
/// whose plugin is not loaded in this app — are dropped with a warning rather
/// than failing the whole load.
///
/// `keep_scripts` controls the per-node `scripts` table: when `true` the tables
/// are preserved so a loader can produce pending managed-script attachments; when
/// `false` they are dropped with a warning (preview/screenshot renders geometry,
/// not behavior).
///
/// Returns the canonical scene plus human-readable warnings for everything that
/// was dropped; callers surface them however they wish (console log, `PlayLog`,
/// or not at all).
pub fn canonicalize_scene(
    scene: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let mut warnings = Vec::new();
    let mut out = scene.clone();
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            match registry.get_by_name(name) {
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
                "Scripts on '{}' are not executed in this preview.",
                node.name
            ));
            node.scripts = toml::Table::new();
        }
    }
    (out, warnings)
}

/// Load the real mesh asset for every [`MeshFilter`] whose handle references an
/// imported mesh that is not loaded yet, fetching the cached mesh bytes (ACM)
/// for an asset id via `resolve`. Returns the number of meshes loaded.
///
/// Call this *before* [`inject_placeholder_geometry`] so a placeholder cube only
/// stands in for geometry that genuinely could not be resolved (not imported
/// yet, or missing from the cache) rather than every mesh.
///
/// `resolve` is the seam to the project's import cache: the editor viewport
/// reads `<project>/.acacia-cache/imports/<profile>/<id>.bin`, while the headless
/// screenshot route can supply its own resolver (or none, falling back to
/// placeholders) in contexts without a project on disk.
pub fn hydrate_mesh_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    // Snapshot the filters that still need a mesh: a real asset id, not loaded.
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
            // A corrupt or non-mesh cache entry just falls back to a placeholder.
            Err(_) => continue,
        };
        // The handle was created by the component deserializer carrying the real
        // asset id but no data; fill it in place (set_loaded is interior-mutable)
        // so the renderer picks up the real geometry next frame.
        if let Some(filter) = world.get_component::<MeshFilter>(entity) {
            filter.mesh.set_loading();
            if filter.mesh.set_loaded(mesh) {
                loaded += 1;
            }
        }
    }
    loaded
}

/// Give every [`MeshRenderer`] whose mesh asset is not loaded a placeholder unit
/// cube and a default material, so a headless preview of a scene shows box
/// stand-ins for geometry that has not been imported yet rather than nothing.
/// Renderers whose mesh and material already resolve are left untouched, so real
/// game scenes render their actual assets.
pub fn inject_placeholder_geometry(world: &mut World) {
    // One shared, pre-loaded cube for every placeholder.
    let placeholder = Handle::<Mesh>::new(AssetId::new());
    placeholder.set_loading();
    placeholder.set_loaded(cube_mesh());

    let renderers: Vec<(Entity, MaterialId)> = world
        .iter_all_instances::<MeshRenderer>()
        .iter()
        .map(|(entity, renderer)| (*entity, renderer.material))
        .collect();

    for (entity, material) in renderers {
        let needs_mesh = world
            .get_component::<MeshFilter>(entity)
            .map(|filter| filter.mesh.get().is_none())
            .unwrap_or(true);
        if needs_mesh {
            world.add_component(
                entity,
                MeshFilter {
                    mesh: placeholder.clone(),
                    lod_meshes: Vec::new(),
                },
            );
        }

        let has_material = world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(material));
        if !has_material {
            if let Some(store) = world.get_resource_mut::<MaterialStore>() {
                store.insert(
                    material,
                    UnlitMaterial {
                        base_color: [0.85, 0.45, 0.25, 1.0],
                        ..Default::default()
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_mesh::{encode_mesh, sphere_mesh};

    #[test]
    fn hydrate_loads_the_real_mesh_for_an_unloaded_filter() {
        let mut app = build_scene_preview_app();
        let entity = app.world.spawn();
        let asset_id = AssetId::new();
        app.world.add_component(
            entity,
            MeshFilter {
                mesh: Handle::<Mesh>::new(asset_id),
                lod_meshes: Vec::new(),
            },
        );

        // A 32x16 sphere has many more verts than the placeholder cube, so the
        // vertex count is an unambiguous proof the real asset loaded.
        let sphere = sphere_mesh(32, 16);
        let expected_verts = sphere.positions.len();
        let bytes = encode_mesh(&sphere);
        let loaded = hydrate_mesh_assets(&mut app.world, |id| {
            (id == asset_id).then(|| bytes.clone())
        });
        assert_eq!(loaded, 1);

        let filter = app.world.get_component::<MeshFilter>(entity).unwrap();
        let mesh = filter.mesh.get().expect("mesh should be loaded");
        assert_eq!(mesh.positions.len(), expected_verts);
    }

    #[test]
    fn hydrate_leaves_unresolved_filters_for_the_placeholder() {
        let mut app = build_scene_preview_app();
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            MeshFilter {
                mesh: Handle::<Mesh>::new(AssetId::new()),
                lod_meshes: Vec::new(),
            },
        );

        // A resolver that never resolves loads nothing and leaves the handle empty
        // so inject_placeholder_geometry can stand in a cube afterwards.
        let loaded = hydrate_mesh_assets(&mut app.world, |_| None);
        assert_eq!(loaded, 0);
        assert!(app
            .world
            .get_component::<MeshFilter>(entity)
            .unwrap()
            .mesh
            .get()
            .is_none());
    }
}
