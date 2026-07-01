use std::path::PathBuf;

use acacia_core::Entity;
use acacia_editor_runtime::RuntimeUiCanvasSnapshot;
use acacia_loader::{AssetServer, BinaryCatalog, LocalProvider};
use acacia_node::{load_node_file_into_world_with_sources, NodeComponentRegistry, NodeFile};
use acacia_render::camera::Camera3D;
use acacia_render::components::MeshFilter;

#[cfg(feature = "editor-package-acacia-ui")]
use crate::viewport_world::hydrate_ui_document_assets;
use crate::viewport_world::{
    canonicalize_node_file, canonicalize_project_node_file, hydrate_material_assets,
    hydrate_mesh_assets,
};

#[cfg(feature = "editor-package-acacia-ui")]
use super::assets::read_html_source_from_registry;
use super::assets::{
    preload_viewport_asset_handles, read_source_from_registry, viewport_asset_status,
    ViewportAssetStatus,
};
use super::camera::WorldCameraMode;
use super::transforms::apply_live_node_transform;
use super::ViewportRenderer;
use crate::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    /// Point the viewport at the project's mesh import cache so `set_world` can
    /// load real geometry. `dir` is the per-profile import directory, e.g.
    /// `<project>/.acacia-cache/imports/desktop`. Takes effect on the next
    /// `set_world`/`reload_world`.
    pub fn set_mesh_cache_dir(&mut self, dir: PathBuf) {
        self.mesh_cache_dir = Some(dir);
    }

    /// Point the viewport at the project root so `set_world` can resolve
    /// material source bytes from `assets.registry` for materials that are not
    /// in the import cache. Takes effect on the next `set_world`/`reload_world`.
    pub fn set_project_root(&mut self, dir: PathBuf) {
        self.project_root = Some(dir);
    }

    /// Mount a built runtime data directory (`.../data` containing
    /// `catalog.bin`) so 2D sprites, atlases, tile data, and imported textures
    /// resolve through the same asset server path as the runtime.
    pub fn mount_asset_data_dir(&mut self, dir: PathBuf) -> Result<(), String> {
        let catalog_path = dir.join("catalog.bin");
        if !catalog_path.exists() {
            return Err(format!(
                "asset catalog not found at {}",
                catalog_path.display()
            ));
        }

        let bytes = std::fs::read(&catalog_path)
            .map_err(|err| format!("read {} failed: {err}", catalog_path.display()))?;
        let catalog = BinaryCatalog::from_bytes(&bytes)
            .map_err(|err| format!("decode {} failed: {err}", catalog_path.display()))?;
        let server = self
            .app
            .world
            .get_resource_mut::<AssetServer>()
            .ok_or("asset server is not registered")?;
        server.add_catalog(catalog);
        server.add_provider(LocalProvider::new(dir));
        Ok(())
    }

    /// Execute a console command string against the viewport's preview world and
    /// return its result. Commands operate on the edit-time preview world (which
    /// has scripts dropped), not a running play session.
    pub fn execute_command(&mut self, input: &str) -> acacia_console::CommandResult {
        self.command_registry
            .execute_with_world(input, Some(&mut self.app.world))
    }

    /// Load `node_file` into the render world for display. Authoring components are
    /// canonicalized to descriptor-id form and instantiated. Meshes are hydrated
    /// from the real import cache when available; missing meshes stay missing.
    /// Cameras authored in the world document are disabled so the editor camera
    /// drives the view.
    ///
    /// Intended to be called once after construction; it adds entities and does
    /// not clear a previously loaded world. Use [`reload_world`](Self::reload_world)
    /// to replace the current render world.
    pub fn set_world(&mut self, node_file: &NodeFile) -> Result<(), String> {
        self.load_world(node_file, WorldCameraMode::Editor)
    }

    fn load_world(
        &mut self,
        node_file: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), String> {
        let canonical = {
            let registry = self
                .app
                .world
                .get_resource::<NodeComponentRegistry>()
                .ok_or("node component registry is not registered")?;
            let (canonical, _warnings) =
                if node_file.nodes.iter().any(|node| node.instance.is_some()) {
                    let project_root = self
                        .project_root
                        .as_deref()
                        .ok_or("project root is required to load node instances")?;
                    canonicalize_project_node_file(node_file, registry, false, project_root)?
                } else {
                    canonicalize_node_file(node_file, registry, false)
                };
            canonical
        };
        let result = load_node_file_into_world_with_sources(&mut self.app.world, &canonical)
            .map_err(|err| format!("world load failed: {err}"))?;
        // Remember which entity came from which authoring node so a viewport pick
        // can resolve back to the id `World.Selection.Set` matches against.
        for (node_id, entity) in &result.source_entities {
            self.entity_to_node.insert(*entity, node_id.to_string());
        }
        // Track the spawned entities so the next reload can clear exactly them.
        self.world_entities.extend(result.load.all_entities);
        preload_viewport_asset_handles(&self.app.world);
        if let Some(cache) = self.mesh_cache_dir.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
                std::fs::read(cache.join(format!("{id}.bin"))).ok()
            });
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        if let Some(root) = self.project_root.clone() {
            hydrate_ui_document_assets(&mut self.app.world, |id| {
                read_html_source_from_registry(&root, id)
            });
        }
        // Materials never reach the viewport through the runtime catalog (a
        // fresh project has none), so resolve their bytes directly: the import
        // cache first, then the source file named by `assets.registry`.
        let material_cache = self.mesh_cache_dir.clone();
        let material_root = self.project_root.clone();
        if material_cache.is_some() || material_root.is_some() {
            let texture_cache = material_cache.clone();
            let texture_root = material_root.clone();
            hydrate_material_assets(
                &mut self.app.world,
                |id| {
                    if let Some(cache) = material_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    material_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
                // Texture import-cache files use the `.tex` extension (ATEX
                // container); fall back to `.bin`, then the source image named
                // by `assets.registry`. `ImageLoader` decodes ATEX and raw
                // source formats alike, so a single decode path covers both.
                |id| {
                    if let Some(cache) = texture_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.tex"))) {
                            return Some(bytes);
                        }
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    texture_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
            );
        }
        if camera_mode == WorldCameraMode::Editor && !self.view_mode_locked {
            self.view_mode = if self.has_2d_editor_surface() && !self.has_3d_editor_surface() {
                ViewportViewMode::D2
            } else {
                ViewportViewMode::D3
            };
        }
        if camera_mode == WorldCameraMode::Editor {
            self.disable_world_cameras();
        }
        Ok(())
    }

    pub(super) fn viewport_asset_status(&self) -> ViewportAssetStatus {
        viewport_asset_status(&self.app.world)
    }

    /// Clear the previously loaded world and load `world` in its place,
    /// preserving the persistent editor camera. This is the reflect path used
    /// after inspector edits (and per play-mode frame): it re-shows the current
    /// world without rebuilding the `App`, so there is no GPU device or
    /// frame-target churn.
    pub fn reload_world(&mut self, world: &NodeFile) -> Result<(), String> {
        self.reload_world_with_camera_mode(world, WorldCameraMode::Editor)
    }

    /// Replace the current display world for Game View. Authored cameras remain
    /// enabled so the runtime/game camera stack, not the editor camera, drives
    /// rendering.
    pub fn reload_runtime_world(&mut self, world: &NodeFile) -> Result<(), String> {
        self.reload_world_with_camera_mode(world, WorldCameraMode::Runtime)
    }

    pub fn apply_runtime_ui_snapshots(
        &mut self,
        snapshots: &[RuntimeUiCanvasSnapshot],
    ) -> Result<(), String> {
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        {
            if snapshots.is_empty() {
                return Ok(());
            }
            return Err("runtime UI snapshots require editor-package-acacia-ui".to_string());
        }

        #[cfg(feature = "editor-package-acacia-ui")]
        {
            if snapshots.is_empty() {
                return Ok(());
            }

            let mut resolved = Vec::with_capacity(snapshots.len());
            for snapshot in snapshots {
                let node_id = snapshot.node_id.to_string();
                let entity = self
                    .entity_to_node
                    .iter()
                    .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity))
                    .ok_or_else(|| {
                        format!(
                            "runtime UICanvas node {} is not present in the Game View renderer",
                            snapshot.node_id
                        )
                    })?;
                resolved.push((entity, snapshot));
            }

            acacia_ui::systems::ui_canvas_sync_system(&mut self.app.world);
            let store = self
                .app
                .world
                .get_resource_mut::<acacia_ui::UiDocumentStore>()
                .ok_or("Game View renderer has no UiDocumentStore")?;
            for (entity, snapshot) in resolved {
                let state = store.get_mut(entity).ok_or_else(|| {
                    format!(
                        "runtime UICanvas node {} is not mounted in the Game View renderer",
                        snapshot.node_id
                    )
                })?;
                acacia_ui::systems::replace_canvas_state_document(state, &snapshot.document);
            }
            Ok(())
        }
    }

    /// Apply a live PlayMode snapshot to the already-loaded render world without
    /// despawning or reloading authored render components. The live snapshot is
    /// the runtime state; this renderer's loaded world is the authored visual
    /// state. Both must share stable node ids.
    pub fn apply_runtime_snapshot(
        &mut self,
        live: &NodeFile,
        ui_snapshots: &[RuntimeUiCanvasSnapshot],
    ) -> Result<(), String> {
        for node in &live.nodes {
            let entity = self.app.world.lookup_by_id(node.id).ok_or_else(|| {
                format!(
                    "runtime node {} ({}) is not loaded in the render world",
                    node.id, node.name
                )
            })?;
            if !self.world_entities.contains(&entity) {
                return Err(format!(
                    "runtime node {} ({}) resolved outside the loaded render world",
                    node.id, node.name
                ));
            }
            apply_live_node_transform(&mut self.app.world, entity, node)?;
        }

        self.app.world.propagate_transforms_3d();
        self.app.world.propagate_transforms_2d();
        self.apply_runtime_ui_snapshots(ui_snapshots)
    }

    fn reload_world_with_camera_mode(
        &mut self,
        world: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), String> {
        // Despawn only the entities spawned by the previous load. The editor
        // camera (spawned in `new`) is never tracked here, so it survives.
        for entity in std::mem::take(&mut self.world_entities) {
            // `despawn` is a no-op on an already-dead entity (e.g. a child
            // despawned together with its parent), so this never double-frees.
            self.app.world.despawn(entity);
        }
        // The pick map is keyed by the entities we just cleared; rebuild it from
        // the fresh load rather than carrying stale ids.
        self.entity_to_node.clear();
        self.load_world(world, camera_mode)
    }

    /// Number of entities tracked from the current world load. Test-support for
    /// asserting `reload_world` clears rather than accumulates; unused by the
    /// binary itself.
    #[allow(dead_code)]
    pub fn world_entity_count(&self) -> usize {
        self.world_entities.len()
    }

    /// Number of current world entities with an actually loaded mesh. Excludes
    /// persistent editor-only grid/gizmo meshes by checking only tracked world
    /// entities.
    #[allow(dead_code)]
    pub fn loaded_world_mesh_count(&self) -> usize {
        self.world_entities
            .iter()
            .filter(|entity| {
                self.app
                    .world
                    .get_component::<MeshFilter>(**entity)
                    .and_then(|filter| filter.mesh.get())
                    .is_some()
            })
            .count()
    }

    /// Disable every `Camera3D` except the editor camera, so the editor view is
    /// the only one rendered (the world's own cameras are for play, not editing).
    fn disable_world_cameras(&mut self) {
        let others: Vec<Entity> = self
            .app
            .world
            .iter_all_instances::<Camera3D>()
            .iter()
            .map(|(entity, _)| *entity)
            .filter(|entity| *entity != self.camera)
            .collect();
        for entity in others {
            if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(entity) {
                camera.enabled = false;
            }
        }
    }
}
