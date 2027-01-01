macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use std::path::PathBuf;
use std::sync::Arc;

use acacia_asset::ImportTarget;
use acacia_core::engine::ToGlam;
use acacia_ecs::WorldTransform3D;
use acacia_editor::play::PlayUICanvasSnapshot;
use acacia_node::{
    NodeComponentRegistry, NodeData, NodeFile, load_node_file_into_world_with_sources,
};
use glam::Vec3;

use acacia_editor_host::world_view::canonicalize::{canonicalize_node_file, canonicalize_project_node_file};

use acacia_editor_host::world_view::extensions::{WorldViewAssetStatus, WorldViewImportStore};
use super::camera::WorldCameraMode;
use super::transforms::apply_live_node_transform;
use super::{RuntimeSnapshotError, ViewportError, ViewportRenderer};
use acacia_editor_host::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    /// Point the viewport at one exact project-import target.
    #[doc(hidden)]
    pub fn set_project_import_store(
        &mut self,
        project_root: PathBuf,
        target: ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        let store = Arc::new(acacia_asset::ProjectImportStore::open(&project_root)?);
        crate::project_shaders::mount_world_project_imports(&mut self.app.world, &store, &target)?;
        self.import_store = Some(WorldViewImportStore::new(project_root, store, target));
        self.tool_meshes.clear();
        Ok(())
    }

    /// Point the viewport at the project root for resolving project-authored
    /// node instances, which takes effect on the next
    /// `set_world`/`reload_world`, and draw the 2D layer where the project's
    /// player draws it.
    #[doc(hidden)]
    pub fn set_project_root(&mut self, dir: PathBuf) {
        for extension in &self.extensions {
            extension.set_project_root(&mut self.app, &dir);
        }
        self.project_root = Some(dir);
    }

    /// Execute a console command string against the viewport's preview world and
    /// return its result. Commands operate on the edit-time preview world (which
    /// has scripts dropped), not a running play session.
    #[doc(hidden)]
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
    #[doc(hidden)]
    pub fn set_world(&mut self, node_file: &NodeFile) -> Result<(), ViewportError> {
        self.load_world(node_file, WorldCameraMode::Editor)
    }

    fn prepare_world(&mut self, node_file: &NodeFile, replace_existing: bool) -> Result<NodeFile, ViewportError> {
        self.refresh_import_store_snapshot()?;
        let mut failed_loads = Vec::new();
        let canonical = {
            let registry = self
                .app
                .world
                .get_resource::<NodeComponentRegistry>()
                .ok_or(ViewportError::MissingComponentRegistry)?;
            if node_file.nodes.iter().any(|node| node.instance.is_some()) {
                let project_root = self
                    .project_root
                    .as_deref()
                    .ok_or(ViewportError::MissingProjectRoot)?;
                canonicalize_project_node_file(node_file, &registry, false, project_root, &mut failed_loads)
                    .map_err(|error| ViewportError::Canonicalize(Box::new(error)))
            } else {
                Ok(canonicalize_node_file(node_file, &registry, false))
            }
        };
        if let Some(store) = self.import_store.as_ref() {
            for failed in failed_loads {
                store.report_failed_load(failed);
            }
        }
        let (canonical, _warnings) = canonical?;
        let replacing = if replace_existing {
            self.world_entities.as_slice()
        } else {
            &[]
        };
        validate_prepared_world(&self.app.world, replacing, &canonical)?;
        Ok(canonical)
    }

    fn spawn_prepared_world(
        &mut self,
        canonical: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), ViewportError> {
        self.skipped_runtime_nodes.clear();
        let result = load_node_file_into_world_with_sources(&mut self.app.world, canonical)
            .map_err(|err| ViewportError::WorldLoad(Box::new(err)))?;
        // Remember which entity came from which authoring node so a viewport pick
        // can resolve back to the id `Session.Selection.Set` matches against.
        for (node_id, entity) in &result.source_entities {
            self.entity_to_node.insert(*entity, node_id.to_string());
        }
        // Track the spawned entities so the next reload can clear exactly them.
        self.world_entities.extend(result.load.all_entities);
        let hydrated_materials = self.hydrate_loaded_world_assets()?;
        crate::project_shaders::prepare_world_after_hydration(&mut self.app.world, hydrated_materials)
            .map_err(|err| ViewportError::PrepareWorld(Box::new(err)))?;
        if camera_mode == WorldCameraMode::Editor && !self.view_mode_locked {
            self.view_mode = if self.has_2d_editor_surface() && !self.has_3d_editor_surface() {
                ViewportViewMode::D2
            } else {
                ViewportViewMode::D3
            };
        }
        // Freshly spawned entities only carry `Transform3D`/`Transform2D`
        // (the node loader never writes `WorldTransform3D` directly); without this,
        // `WorldTransform3D` stays absent until the next engine tick's propagation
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

    #[doc(hidden)]

    $test_visibility fn load_world(
        &mut self,
        node_file: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), ViewportError> {
        let canonical = self.prepare_world(node_file, false)?;
        self.spawn_prepared_world(&canonical, camera_mode)
    }

    #[doc(hidden)]

    $test_visibility fn viewport_asset_status(&self) -> WorldViewAssetStatus {
        let mut total = WorldViewAssetStatus::default();
        for extension in &self.extensions {
            let status = extension.asset_status(&self.app.world);
            total.sprites += status.sprites;
            total.anim_clips += status.anim_clips;
            total.tilesets += status.tilesets;
            total.tile_data += status.tile_data;
            total.shape_profiles += status.shape_profiles;
            total.ui_documents += status.ui_documents;
            total.loading += status.loading;
            total.failed += status.failed;
            total.missing += status.missing;
        }
        total
    }

    /// Clear the previously loaded world and load `world` in its place,
    /// preserving the persistent editor camera. This is the reflect path used
    /// after inspector edits (and per play-mode frame): it re-shows the current
    /// world without rebuilding the `App`, so there is no GPU device or
    /// frame-target churn.
    #[doc(hidden)]
    pub fn reload_world(&mut self, world: &NodeFile) -> Result<(), ViewportError> {
        self.reload_world_with_camera_mode(world, WorldCameraMode::Editor)
    }

    /// Replace the current display world for Game View. Authored cameras remain
    /// enabled so the runtime/game camera stack, not the editor camera, drives
    /// rendering.
    #[doc(hidden)]
    pub fn reload_runtime_world(&mut self, world: &NodeFile) -> Result<(), ViewportError> {
        self.reload_world_with_camera_mode(world, WorldCameraMode::Runtime)
    }

    #[doc(hidden)]

    pub fn apply_runtime_ui_snapshots(
        &mut self,
        snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), ViewportError> {
        let mut errors = Vec::new();
        for extension in &mut self.extensions {
            if let Err(error) = extension.restore_ui(
                &mut self.app.world,
                &self.entity_to_node,
                &mut self.skipped_runtime_nodes,
                snapshots,
            ) {
                errors.push(RuntimeSnapshotError::UIRestore(Box::new(error)));
            }
        }
        reported(errors)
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
    #[doc(hidden)]
    pub fn apply_runtime_snapshot(
        &mut self,
        live: &[NodeData],
        ui_snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), ViewportError> {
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
        if let Err(ViewportError::RuntimeSnapshot(ui_errors)) = self.apply_runtime_ui_snapshots(ui_snapshots) {
            errors.extend(ui_errors);
        }
        reported(errors)
    }

    #[doc(hidden)]

    $test_visibility fn apply_runtime_node(&mut self, node: &NodeData) -> Result<bool, RuntimeSnapshotError> {
        let entity = self.app.world.lookup_by_id(node.id).ok_or_else(|| {
            RuntimeSnapshotError::NodeNotLoaded {
                id: node.id,
                name: node.name.to_string(),
            }
        })?;
        if !self.world_entities.contains(&entity) {
            return Err(RuntimeSnapshotError::NodeOutsideWorld {
                id: node.id,
                name: node.name.to_string(),
            });
        }
        apply_live_node_transform(&mut self.app.world, entity, node)
    }

    #[doc(hidden)]

    $test_visibility fn reload_world_with_camera_mode(
        &mut self,
        world: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), ViewportError> {
        // Prepare and validate the replacement world before touching the
        // currently loaded scene so any failure keeps the old entities and
        // pick map intact.
        let canonical = self.prepare_world(world, true)?;
        self.frame_override = None;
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
        self.spawn_prepared_world(&canonical, camera_mode)?;
        self.invalidate_convergence();
        Ok(())
    }

    /// Number of entities tracked from the current world load. Test-support for
    /// asserting `reload_world` clears rather than accumulates; unused by the
    /// binary itself.
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn world_entity_count(&self) -> usize {
        self.world_entities.len()
    }

    /// Number of current world entities with an actually loaded mesh. Excludes
    /// persistent editor-only grid/gizmo meshes by checking only tracked world
    /// entities.
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn loaded_world_mesh_count(&self) -> usize {
        self.world_entities
            .iter()
            .filter(|entity| self.loaded_mesh_bounds(**entity).is_some())
            .count()
    }

    /// World-space axis-aligned bounds of every loaded world mesh, or `None` when
    /// no tracked entity carries a mesh. Each mesh's local bounds box is
    /// transformed by its `WorldTransform3D` (all eight corners, so rotation is
    /// respected) and unioned. Non-finite corners are skipped so the result is
    /// always finite when `Some`. Used to frame a model thumbnail's camera.
    #[doc(hidden)]
    pub fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut found = false;
        for &entity in &self.world_entities {
            let Some((local_min, local_max)) = self.loaded_mesh_bounds(entity) else {
                continue;
            };
            if !local_min.is_finite() || !local_max.is_finite() {
                continue;
            }
            let transform = self.app.world.get_component::<WorldTransform3D>(entity);
            for corner in aabb_corners(local_min, local_max) {
                let world = match transform.as_ref() {
                    Some(t) => t.rotation().to_glam() * (corner * t.scale().to_glam()) + t.position().to_glam(),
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

    /// The local bounds of an entity's loaded mesh.
    fn loaded_mesh_bounds(&self, entity: acacia_core::Entity) -> Option<(Vec3, Vec3)> {
        self.view_3d
            .as_ref()?
            .mesh_bounds(&self.app.world, entity)
    }
}

/// Validate a canonicalized `NodeFile` before replacing an existing render
/// world so structural, transform, name, hierarchy and component-schema errors
/// reject the reload before any current entity is despawned.
fn validate_prepared_world(
    world: &acacia_ecs::World,
    replacing: &[acacia_core::Entity],
    canonical: &NodeFile,
) -> Result<(), ViewportError> {
    acacia_node::validate_node_file(canonical).map_err(|err| ViewportError::WorldLoad(Box::new(err)))?;
    let parents: std::collections::HashMap<uuid::Uuid, Option<uuid::Uuid>> =
        canonical.nodes.iter().map(|node| (node.id, node.parent)).collect();
    let mut has_root = false;
    for node in &canonical.nodes {
        if node.parent.is_none() {
            has_root = true;
        }
        let mut cursor = node.parent;
        let mut steps = 0;
        while let Some(parent_id) = cursor {
            steps += 1;
            if steps > parents.len() {
                return Err(ViewportError::CyclicHierarchy);
            }
            cursor = parents.get(&parent_id).copied().flatten();
        }
        acacia_node::name::validate(&node.name)
            .map_err(|reason| ViewportError::InvalidNodeName { id: node.id, reason })?;
        if let Some(transform) = &node.transform_3d {
            acacia_node::load::transform_from_data(node.id, transform)
                .map_err(|err| ViewportError::WorldLoad(Box::new(err)))?;
        }
        if let Some(transform) = &node.transform_2d {
            acacia_node::load::transform_2d_from_data(node.id, transform)
                .map_err(|err| ViewportError::WorldLoad(Box::new(err)))?;
        }
        if let Some(existing) = world.lookup_by_id(node.id)
            && !replacing.contains(&existing)
        {
            return Err(ViewportError::DuplicateNodeUuid { id: node.id });
        }
    }
    if !has_root {
        return Err(ViewportError::MissingRootNode);
    }
    let registry = world
        .get_resource::<NodeComponentRegistry>()
        .ok_or(ViewportError::MissingComponentRegistry)?;
    let policy = world.get_resource::<acacia_node::NodeLoadPolicy>();
    for node in &canonical.nodes {
        for (component_name, value) in &node.components {
            if policy
                .as_ref()
                .is_some_and(|policy| policy.leaves_out_component(component_name))
            {
                continue;
            }
            let payload = acacia_node::file::try_decode_component_payload(component_name, value).map_err(|source| {
                ViewportError::ComponentPayload {
                    component: component_name.clone(),
                    source: Box::new(source),
                }
            })?;
            let descriptor = registry
                .get_by_descriptor_id(payload.descriptor_id)
                .ok_or_else(|| ViewportError::UnknownComponent {
                    descriptor_id: payload.descriptor_id.to_string(),
                })?;
            if !world.component_is_enableable(descriptor.type_id)
                && value
                    .as_table()
                    .and_then(|table| table.get(acacia_node::COMPONENT_METADATA_TABLE))
                    .and_then(acacia_binary::Value::as_table)
                    .is_some_and(|metadata| metadata.contains_key(acacia_node::COMPONENT_ENABLED_FIELD))
            {
                return Err(ViewportError::EnablementUnsupported {
                    component: descriptor.name.to_string(),
                });
            }
            acacia_node::file::decode_component_fields(&descriptor.component_descriptor, &payload.fields).map_err(
                |source| ViewportError::ComponentFields {
                    component: descriptor.name.to_string(),
                    source: Box::new(source),
                },
            )?;
        }
    }
    Ok(())
}

/// The eight corners of an axis-aligned box, so a rotated `WorldTransform3D`
/// yields a correct world-space bounds union rather than only transforming the
/// min/max pair.
#[doc(hidden)]
$test_visibility fn aabb_corners(min: Vec3, max: Vec3) -> [Vec3; 8] {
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

#[doc(hidden)]

$test_visibility fn reported(errors: Vec<RuntimeSnapshotError>) -> Result<(), ViewportError> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ViewportError::RuntimeSnapshot(errors))
    }
}



    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
