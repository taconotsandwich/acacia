use std::path::PathBuf;
use std::sync::Arc;

use acacia_asset::ImportTarget;
use acacia_ecs::GlobalTransform3D;
use acacia_editor::play::PlayUiCanvasSnapshot;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::play::{PlayUiDocumentSnapshot, PlayUiNodeKind};
use acacia_loader::{AssetServer, BinaryCatalog, LocalProvider};
use acacia_node::{load_node_file_into_world_with_sources, NodeComponentRegistry, NodeFile};
use acacia_render3d::components::MeshFilter3D;
use acacia_render3d::Camera3D;
use glam::Vec3;

use crate::viewport_world::{canonicalize_node_file, canonicalize_project_node_file};

use super::assets::{viewport_asset_status, ViewportAssetStatus};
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
        self.import_store = Some(ViewportImportStore {
            project_root,
            store,
            target,
        });
        Ok(())
    }

    /// Point the viewport at the project root for resolving project-authored
    /// node instances. Takes effect on the next `set_world`/`reload_world`.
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
        if camera_mode == WorldCameraMode::Editor {
            self.disable_world_cameras();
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
                let dom = dom_from_play_snapshot(&snapshot.document).map_err(|error| {
                    format!(
                        "runtime UICanvas node {} has an invalid document snapshot: {error}",
                        snapshot.node_id
                    )
                })?;
                let document = acacia_ui::UIDocument::new(dom, state.stylesheets.clone());
                acacia_ui::systems::replace_canvas_state_document(state, &document);
                apply_play_snapshot_mounted_state(state, &snapshot.document);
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
        ui_snapshots: &[PlayUiCanvasSnapshot],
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

    /// Disable every `Camera3D` except the editor camera, so the editor view is
    /// the only one rendered (the world's own cameras are for play, not editing).
    fn disable_world_cameras(&mut self) {
        let mut others = Vec::new();
        self.app.world.for_each_instance::<Camera3D>(|entity, _| {
            if entity != self.camera {
                others.push(entity);
            }
        });
        for entity in others {
            if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(entity) {
                camera.enabled = false;
            }
        }
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn dom_from_play_snapshot(snapshot: &PlayUiDocumentSnapshot) -> Result<acacia_ui::DomTree, String> {
    if snapshot.nodes.is_empty() {
        return Err("document has no nodes".to_string());
    }

    let node_count = snapshot.nodes.len();
    let root = snapshot.root as usize;
    if root >= node_count {
        return Err(format!(
            "root {} is outside the {}-node document",
            snapshot.root, node_count
        ));
    }

    let mut parents = vec![None; node_count];
    for (parent_index, node) in snapshot.nodes.iter().enumerate() {
        let parent_index = u32::try_from(parent_index)
            .map_err(|_| "document has more nodes than the snapshot format supports")?;
        for &child in &node.children {
            let child_index = child as usize;
            if child_index >= node_count {
                return Err(format!(
                    "node {parent_index} references missing child {child}"
                ));
            }
            if child == snapshot.root {
                return Err(format!("root {} cannot be a child", snapshot.root));
            }
            if let Some(previous_parent) = parents[child_index].replace(parent_index) {
                return Err(format!(
                    "node {child} has multiple parents ({previous_parent} and {parent_index})"
                ));
            }
        }
    }

    let mut visited = vec![false; node_count];
    let mut pending = vec![snapshot.root];
    while let Some(index) = pending.pop() {
        let index_usize = index as usize;
        if visited[index_usize] {
            return Err(format!("node {index} is reachable more than once"));
        }
        visited[index_usize] = true;
        pending.extend(snapshot.nodes[index_usize].children.iter().copied());
    }
    if let Some(index) = visited.iter().position(|visited| !visited) {
        return Err(format!("node {index} is disconnected from the root"));
    }

    let nodes = snapshot
        .nodes
        .iter()
        .enumerate()
        .map(|(index, snapshot_node)| {
            let mut node = match snapshot_node.kind {
                PlayUiNodeKind::Element => acacia_ui::DomNode::new(&snapshot_node.tag),
                PlayUiNodeKind::Text => acacia_ui::DomNode::new_text(
                    snapshot_node.text_content.clone().unwrap_or_default(),
                ),
            };
            node.id = snapshot_node.id.clone();
            node.classes = snapshot_node.classes.clone();
            node.attributes = snapshot_node.attributes.clone();
            node.parent = parents[index];
            node.children = snapshot_node.children.clone();
            node
        })
        .collect();

    Ok(acacia_ui::DomTree {
        nodes,
        root: snapshot.root,
    })
}

/// Mirror the live canvas's own state -- what it hovers, presses, focuses and
/// how far it has scrolled -- onto the instance the Game View renderer mounted.
///
/// The snapshot's tree is the document, and the mounted state beside it is what
/// the running canvas made of it, so the two halves are applied separately.
#[cfg(feature = "editor-package-acacia-ui")]
fn apply_play_snapshot_mounted_state(
    state: &mut acacia_ui::MountedUiInstance,
    snapshot: &PlayUiDocumentSnapshot,
) {
    for (index, snapshot_node) in snapshot.nodes.iter().enumerate() {
        let Some(mounted) = state.nodes.get_mut(index) else {
            break;
        };
        let mut pseudo_state = acacia_ui::PseudoState::empty();
        pseudo_state.set(
            acacia_ui::PseudoState::HOVER,
            snapshot_node.pseudo_state.hovered,
        );
        pseudo_state.set(
            acacia_ui::PseudoState::ACTIVE,
            snapshot_node.pseudo_state.active,
        );
        pseudo_state.set(
            acacia_ui::PseudoState::FOCUS,
            snapshot_node.pseudo_state.focused,
        );
        mounted.pseudo_state = pseudo_state;
        mounted.scroll_offset = snapshot_node.scroll_offset;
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
