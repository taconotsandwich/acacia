use std::path::PathBuf;
use std::sync::Arc;

use acacia_asset::ImportTarget;
use acacia_ecs::GlobalTransform3D;
use acacia_editor::play::PlayUiCanvasSnapshot;
use acacia_loader::AssetServer;
use acacia_node::{
    NodeComponentRegistry, NodeData, NodeFile, load_node_file_into_world_with_sources,
};
use acacia_render3d::components::MeshFilter3D;
use glam::Vec3;

use crate::viewport_world::{canonicalize_node_file, canonicalize_project_node_file};

use super::assets::{ViewportAssetStatus, viewport_asset_status};
use super::camera::WorldCameraMode;
use super::transforms::apply_live_node_transform;
use super::{ViewportImportStore, ViewportRenderer};
use crate::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    /// Point the viewport at one exact project-import target.
    pub fn set_project_import_store(
        &mut self,
        project_root: PathBuf,
        target: ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        let store = Arc::new(acacia_asset::ProjectImportStore::open(&project_root)?);
        let server = self
            .app
            .world
            .get_resource_mut::<AssetServer>()
            .ok_or_else(|| {
                acacia_asset::AssetRegistryError::Import(
                    "viewport asset server is not registered".into(),
                )
            })?;
        acacia_loader::development::mount_project_imports(server, store.clone(), target.clone())?;
        self.import_store = Some(ViewportImportStore {
            project_root,
            store,
            target,
        });
        self.tool_meshes.clear();
        Ok(())
    }

    /// Point the viewport at the project root for resolving project-authored
    /// node instances, which takes effect on the next
    /// `set_world`/`reload_world`, and draw the 2D layer where the project's
    /// player draws it.
    pub fn set_project_root(&mut self, dir: PathBuf) {
        // The editor is the development host, so a `<video src="...">` naming
        // a file the project has not imported yet resolves -- inside the
        // project directory and nowhere else. A shipped player approves no
        // root at all and therefore reads none of them; see
        // `acacia_video::filesystem`.
        #[cfg(feature = "editor-package-acacia-video")]
        if let Some(video) = self
            .app
            .world
            .get_resource_mut::<acacia_video::VideoState>()
        {
            video.allow_filesystem_root(&dir);
        }
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        crate::viewport_world::place_camera2d_layer(&mut self.app, &dir);
        self.project_root = Some(dir);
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
        self.refresh_import_store_snapshot()?;
        self.skipped_runtime_nodes.clear();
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
                    canonicalize_project_node_file(node_file, &registry, false, project_root)?
                } else {
                    canonicalize_node_file(node_file, &registry, false)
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
        self.hydrate_loaded_world_assets()?;
        if camera_mode == WorldCameraMode::Editor && !self.view_mode_locked {
            self.view_mode = if self.has_2d_editor_surface() && !self.has_3d_editor_surface() {
                ViewportViewMode::D2
            } else {
                ViewportViewMode::D3
            };
        }
        // Freshly spawned entities only carry `LocalTransform3D`/`LocalTransform2D`
        // (the node loader never writes `GlobalTransform3D` directly); without this,
        // `GlobalTransform3D` stays absent until the next engine tick's propagation
        // system runs. `update_gizmo` always runs pre-tick (see `rendering.rs`) and
        // has no local-transform fallback (see `selection.rs`), so a reload without
        // this call leaves the gizmo unable to resolve the selected node's position
        // for at least one frame -- this is what wedges the gizmo after an inspector
        // transform edit (`reflect_world_to_viewport` reloads the world), since
        // nothing else forces a tick to happen before the gizmo is drawn again.
        // Mirrors `apply_runtime_snapshot`, which does the same after mutating
        // transforms in place.
        self.app.world.propagate_transforms_3d();
        self.app.world.propagate_transforms_2d();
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
        snapshots: &[PlayUiCanvasSnapshot],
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

            let mut errors = Vec::new();
            let mut resolved = Vec::with_capacity(snapshots.len());
            for snapshot in snapshots {
                let node_id = snapshot.node_id.to_string();
                let entity = self
                    .entity_to_node
                    .iter()
                    .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity));
                if let Some(entity) = entity {
                    resolved.push((entity, snapshot));
                } else if self.skipped_runtime_nodes.insert(snapshot.node_id) {
                    errors.push(format!(
                        "runtime UICanvas node {} is not present in the Game View renderer",
                        snapshot.node_id
                    ));
                }
            }

            acacia_ui::systems::ui_canvas_sync_system(&mut self.app.world);
            let store = self
                .app
                .world
                .get_resource_mut::<acacia_ui::UiDocumentStore>()
                .ok_or("Game View renderer has no UiDocumentStore")?;
            for (entity, snapshot) in resolved {
                let restored = match store.get_mut(entity) {
                    Some(state) => acacia_ui::snapshot::restore(state, &snapshot.presentation)
                        .map_err(|error| {
                            format!(
                                "runtime UICanvas node {} has an invalid document snapshot: {error}",
                                snapshot.node_id
                            )
                        }),
                    None => Err(format!(
                        "runtime UICanvas node {} is not mounted in the Game View renderer",
                        snapshot.node_id
                    )),
                };
                if let Err(error) = restored
                    && self.skipped_runtime_nodes.insert(snapshot.node_id)
                {
                    errors.push(error);
                }
            }
            reported(errors)
        }
    }

    /// Apply a live PlayMode snapshot to the already-loaded render world without
    /// despawning or reloading authored render components. The live snapshot is
    /// the runtime state; this renderer's loaded world is the authored visual
    /// state. Both must share stable node ids.
    ///
    /// A node this world cannot show, such as one the game spawned, is skipped
    /// and the rest of the snapshot still applies. The error names each node
    /// the first time a snapshot skips it after the world loads, so applying
    /// the next snapshot does not report it again.
    pub fn apply_runtime_snapshot(
        &mut self,
        live: &[NodeData],
        ui_snapshots: &[PlayUiCanvasSnapshot],
    ) -> Result<(), String> {
        let mut errors = Vec::new();
        let mut changed = false;
        for node in live {
            match self.apply_runtime_node(node) {
                Ok(node_changed) => changed |= node_changed,
                Err(error) if self.skipped_runtime_nodes.insert(node.id) => errors.push(error),
                Err(_) => {}
            }
        }
        if changed {
            self.invalidate_convergence();
        }

        self.app.world.propagate_transforms_3d();
        self.app.world.propagate_transforms_2d();
        if let Err(error) = self.apply_runtime_ui_snapshots(ui_snapshots) {
            errors.push(error);
        }
        reported(errors)
    }

    fn apply_runtime_node(&mut self, node: &NodeData) -> Result<bool, String> {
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
        apply_live_node_transform(&mut self.app.world, entity, node)
    }

    fn reload_world_with_camera_mode(
        &mut self,
        world: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), String> {
        #[cfg(feature = "editor-package-acacia-tweening")]
        self.clear_tween_preview();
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
        self.load_world(world, camera_mode)?;
        self.invalidate_convergence();
        Ok(())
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
                    .get_component::<MeshFilter3D>(**entity)
                    .and_then(|filter| filter.mesh.get())
                    .is_some()
            })
            .count()
    }

    /// World-space axis-aligned bounds of every loaded world mesh, or `None` when
    /// no tracked entity carries a mesh. Each mesh's local bounds box is
    /// transformed by its `GlobalTransform3D` (all eight corners, so rotation is
    /// respected) and unioned. Non-finite corners are skipped so the result is
    /// always finite when `Some`. Used to frame a model thumbnail's camera.
    pub fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut found = false;
        for &entity in &self.world_entities {
            let Some(filter) = self.app.world.get_component::<MeshFilter3D>(entity) else {
                continue;
            };
            let Some(mesh) = filter.mesh.get() else {
                continue;
            };
            let local_min = Vec3::from_array(mesh.bounds.min);
            let local_max = Vec3::from_array(mesh.bounds.max);
            if !local_min.is_finite() || !local_max.is_finite() {
                continue;
            }
            let transform = self.app.world.get_component::<GlobalTransform3D>(entity);
            for corner in aabb_corners(local_min, local_max) {
                let world = match transform.as_ref() {
                    Some(t) => t.rotation * (corner * t.scale) + t.position,
                    None => corner,
                };
                if world.is_finite() {
                    min = min.min(world);
                    max = max.max(world);
                    found = true;
                }
            }
        }
        found.then(|| (min.to_array(), max.to_array()))
    }
}

/// The eight corners of an axis-aligned box, so a rotated `GlobalTransform3D`
/// yields a correct world-space bounds union rather than only transforming the
/// min/max pair.
fn aabb_corners(min: Vec3, max: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ]
}

fn reported(errors: Vec<String>) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// GPU coverage of the live editor-viewport path for a CANONICAL imported
/// fragment: an instance of an emitter-style node file (descriptor-id
/// component keys, stable-field-id `fields` payloads) loaded through
/// `reload_world` (the reflect path the editor viewport uses) must expand,
/// canonicalize, and hydrate every member's real mesh and material. The other
/// GPU fixtures (`model_thumbnails::gpu_tests`) author their fragments with
/// friendly component names, so this is the only shell test exercising the
/// canonical encoding end to end.
#[cfg(all(test, feature = "editor-package-acacia-rendering"))]
#[path = "../tests/viewport/world_loading/canonical_fragment_tests/mod.rs"]
mod canonical_fragment_tests;

#[cfg(test)]
#[path = "../tests/viewport/world_loading/mod.rs"]
mod tests;
