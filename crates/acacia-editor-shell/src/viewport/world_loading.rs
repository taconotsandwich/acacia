use std::path::PathBuf;

use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use acacia_editor_runtime::RuntimeUiCanvasSnapshot;
use acacia_loader::{AssetServer, BinaryCatalog, LocalProvider};
use acacia_node::{load_node_file_into_world_with_sources, NodeComponentRegistry, NodeFile};
use acacia_render::camera::Camera3D;
use acacia_render::components::MeshFilter;
use glam::Vec3;

use crate::viewport_world::{canonicalize_node_file, canonicalize_project_node_file};

use super::assets::{viewport_asset_status, ViewportAssetStatus};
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
        self.hydrate_loaded_world_assets();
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
            let Some(mesh) = self
                .app
                .world
                .get_component::<MeshFilter>(entity)
                .and_then(|filter| filter.mesh.get())
            else {
                continue;
            };
            let local_min = Vec3::from_array(mesh.bounds.min);
            let local_max = Vec3::from_array(mesh.bounds.max);
            if !local_min.is_finite() || !local_max.is_finite() {
                continue;
            }
            let transform = self.app.world.get_component::<GlobalTransform3D>(entity);
            for corner in aabb_corners(local_min, local_max) {
                let world = match transform {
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
#[cfg(all(test, feature = "editor-package-acacia-render"))]
mod canonical_fragment_tests {
    #[cfg(feature = "editor-package-acacia-animation")]
    use acacia_animation::clip::AnimationClip3D;
    #[cfg(feature = "editor-package-acacia-animation")]
    use acacia_animation::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef};
    #[cfg(feature = "editor-package-acacia-animation")]
    use acacia_animation::graph::descriptor::encode_clip_graph_descriptor;
    #[cfg(feature = "editor-package-acacia-animation")]
    use acacia_animation::morph::{MorphTarget, MorphTargetData, MorphTargetRef};
    #[cfg(feature = "editor-package-acacia-animation")]
    use acacia_animation::skeleton::{BoneTransform, Skeleton};
    #[cfg(feature = "editor-package-acacia-animation")]
    use acacia_animation::skinning::{Skin, SkinInfluence};
    use acacia_api_desc::{DescriptorKey, FieldId};
    use acacia_asset::{profile_cache_path, project_import_cache_dir};
    use acacia_core::AssetId;
    use acacia_material::MaterialStore;
    use acacia_mesh::{cube_mesh, encode_mesh, sphere_mesh};
    use acacia_node::{
        remap_descendant_id, NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData,
    };
    use acacia_render::components::{MeshFilter, MeshRenderer};
    #[cfg(feature = "editor-package-acacia-animation")]
    use glam::Mat4;
    use uuid::Uuid;

    use super::ViewportRenderer;

    const CRATE_SOURCE_ID: u128 = 0x801;
    const KNOB_SOURCE_ID: u128 = 0x802;

    fn unlit_acaciadata(base_color: [f32; 4]) -> String {
        format!(
            "type = \"acacia.material.unlit\"\n\nbase_color = [{}, {}, {}, {}]\nalpha_mode = \"opaque\"\n",
            base_color[0], base_color[1], base_color[2], base_color[3]
        )
    }

    /// Encode one component entry in the CANONICAL storage form the model
    /// importer's emitter writes (`node_build.rs::stable_component_payload`).
    fn canonical_component_entry(
        component_key: &str,
        fields: &[(&str, toml::Value)],
    ) -> (String, toml::Value) {
        let key = DescriptorKey::new(component_key).expect("valid component key");
        let mut encoded = toml::Table::new();
        for (field_path, value) in fields {
            encoded.insert(
                FieldId::from_component_field(&key, field_path).to_string(),
                value.clone(),
            );
        }
        let mut payload = toml::Table::new();
        payload.insert(
            acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
            toml::Value::Table(encoded),
        );
        (key.descriptor_id().to_string(), toml::Value::Table(payload))
    }

    fn canonical_mesh_components(mesh_id: AssetId, material_id: AssetId) -> toml::Table {
        let mut components = toml::Table::new();
        let (filter_key, filter_payload) = canonical_component_entry(
            "acacia.render3d.MeshFilter3D",
            &[("Mesh", toml::Value::String(mesh_id.to_string()))],
        );
        components.insert(filter_key, filter_payload);
        let (renderer_key, renderer_payload) = canonical_component_entry(
            "acacia.render3d.MeshRenderer3D",
            &[
                ("Material", toml::Value::String(material_id.to_string())),
                ("Enabled", toml::Value::Boolean(true)),
                ("SortLayer", toml::Value::Integer(0)),
                ("SortOrder", toml::Value::Integer(0)),
                ("CastsShadows", toml::Value::Boolean(true)),
            ],
        );
        components.insert(renderer_key, renderer_payload);
        components
    }

    #[cfg(feature = "editor-package-acacia-animation")]
    fn canonical_animation_controller_components(
        skeleton_id: AssetId,
        graph_id: AssetId,
        bone_count: u16,
    ) -> toml::Table {
        let mut components = toml::Table::new();
        for (key, payload) in [
            canonical_component_entry(
                "acacia.animation.SkeletonRef",
                &[("Skeleton", toml::Value::String(skeleton_id.to_string()))],
            ),
            canonical_component_entry(
                "acacia.animation.Animator3D",
                &[
                    ("Graph", toml::Value::String(graph_id.to_string())),
                    ("Speed", toml::Value::Float(1.0)),
                    ("Enabled", toml::Value::Boolean(true)),
                    ("LodLevel", toml::Value::Integer(0)),
                ],
            ),
            canonical_component_entry(
                "acacia.animation.PoseOutput",
                &[("BoneCount", toml::Value::Integer(bone_count as i64))],
            ),
            canonical_component_entry(
                "acacia.animation.SkinningData",
                &[("BoneCount", toml::Value::Integer(bone_count as i64))],
            ),
            canonical_component_entry("acacia.animation.MorphWeights", &[]),
        ] {
            components.insert(key, payload);
        }
        components
    }

    #[cfg(feature = "editor-package-acacia-animation")]
    fn canonical_animation_mesh_components(
        skin_id: AssetId,
        morph_id: AssetId,
        bone_count: u16,
    ) -> toml::Table {
        let mut components = toml::Table::new();
        for (key, payload) in [
            canonical_component_entry(
                "acacia.animation.SkinRef",
                &[("Skin", toml::Value::String(skin_id.to_string()))],
            ),
            canonical_component_entry(
                "acacia.animation.MorphTargetRef",
                &[("Morphs", toml::Value::String(morph_id.to_string()))],
            ),
            canonical_component_entry(
                "acacia.animation.SkinningData",
                &[("BoneCount", toml::Value::Integer(bone_count as i64))],
            ),
        ] {
            components.insert(key, payload);
        }
        components
    }

    fn node_3d(id: u128, name: &str, parent: Option<u128>, components: toml::Table) -> NodeData {
        NodeData {
            id: Uuid::from_u128(id),
            name: name.to_string(),
            order: 0,
            parent: parent.map(Uuid::from_u128),
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components,
            scripts: toml::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }
    }

    /// The emitter-shaped crate fragment: a bare root, a Crate cube, and a Knob
    /// sphere child at +1Y, all components stored canonically.
    fn canonical_crate_fragment(
        crate_mesh: AssetId,
        crate_material: AssetId,
        knob_mesh: AssetId,
        knob_material: AssetId,
    ) -> NodeFile {
        let mut knob = node_3d(
            KNOB_SOURCE_ID,
            "Knob",
            Some(CRATE_SOURCE_ID),
            canonical_mesh_components(knob_mesh, knob_material),
        );
        knob.transform_3d = Some(Transform3DData {
            position: [0.0, 1.0, 0.0],
            ..Transform3DData::default()
        });
        NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x800),
                name: "crate".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                node_3d(0x810, "crate", None, toml::Table::new()),
                node_3d(
                    CRATE_SOURCE_ID,
                    "Crate",
                    Some(0x810),
                    canonical_mesh_components(crate_mesh, crate_material),
                ),
                knob,
            ],
        }
    }

    #[test]
    fn canonical_fragment_instance_hydrates_every_member_mesh_and_material() {
        let mut renderer = ViewportRenderer::new(64, 64);
        if !renderer.gpu_ready() {
            return;
        }

        let project = tempfile::tempdir().unwrap();
        let cache_dir = project_import_cache_dir(project.path()).join("desktop");
        std::fs::create_dir_all(&cache_dir).unwrap();

        let crate_mesh_id = AssetId::new();
        let crate_material_id = AssetId::new();
        let knob_mesh_id = AssetId::new();
        let knob_material_id = AssetId::new();
        let cube = cube_mesh();
        let sphere = sphere_mesh(30, 30);
        assert_ne!(
            cube.vertex_count(),
            sphere.vertex_count(),
            "fixture meshes must be distinguishable by vertex count"
        );
        std::fs::write(
            cache_dir.join(format!("{crate_mesh_id}.bin")),
            encode_mesh(&cube),
        )
        .unwrap();
        std::fs::write(
            cache_dir.join(format!("{knob_mesh_id}.bin")),
            encode_mesh(&sphere),
        )
        .unwrap();
        std::fs::write(
            cache_dir.join(format!("{crate_material_id}.bin")),
            unlit_acaciadata([1.0, 1.0, 1.0, 1.0]),
        )
        .unwrap();
        std::fs::write(
            cache_dir.join(format!("{knob_material_id}.bin")),
            unlit_acaciadata([0.0, 0.2, 0.9, 1.0]),
        )
        .unwrap();

        // Plant the fragment bytes at their import-cache path and register the
        // fragment path, exactly as the model import pipeline would.
        let fragment_asset_id = AssetId::new();
        std::fs::write(
            profile_cache_path(
                &project_import_cache_dir(project.path()),
                "desktop",
                fragment_asset_id,
            ),
            toml::to_string_pretty(&canonical_crate_fragment(
                crate_mesh_id,
                crate_material_id,
                knob_mesh_id,
                knob_material_id,
            ))
            .unwrap(),
        )
        .unwrap();
        let fragment = "assets/dropped/crate.glb#node.acacia";
        std::fs::write(
            project.path().join("assets.registry"),
            format!(
                "[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment}\"\ntype_name = \"Node\"\n"
            ),
        )
        .unwrap();

        // The live editor viewport configuration (`viewport_startup`): project
        // root plus the per-profile import cache as the mesh cache dir.
        renderer.set_project_root(project.path().to_path_buf());
        renderer.set_mesh_cache_dir(cache_dir);

        // The world document the reflect path serializes: a root plus the
        // authored instance node, exactly what drag-to-instantiate saves.
        let instance_root = Uuid::from_u128(0xF00);
        let mut instance = node_3d(0xF00, "crate", Some(0x1), toml::Table::new());
        instance.instance = Some(fragment.to_string());
        let world = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0xAAA),
                name: "main".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![node_3d(0x1, "Root", None, toml::Table::new()), instance],
        };
        renderer
            .reload_world(&world)
            .expect("the canonical fragment instance must expand and load");

        // Expanded member node ids are deterministic; resolve each member's
        // entity through the same pick map the live viewport uses.
        let entity_for = |renderer: &ViewportRenderer, source_id: u128| {
            let node_id =
                remap_descendant_id(instance_root, Uuid::from_u128(source_id)).to_string();
            renderer
                .entity_to_node
                .iter()
                .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity))
                .unwrap_or_else(|| panic!("expanded member {node_id} is in the pick map"))
        };

        let store = renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .expect("viewport world has a MaterialStore");
        for (name, source_id, mesh_id, mesh, material_id) in [
            (
                "Crate",
                CRATE_SOURCE_ID,
                crate_mesh_id,
                &cube,
                crate_material_id,
            ),
            (
                "Knob",
                KNOB_SOURCE_ID,
                knob_mesh_id,
                &sphere,
                knob_material_id,
            ),
        ] {
            let entity = entity_for(&renderer, source_id);
            let filter = renderer
                .app
                .world
                .get_component::<MeshFilter>(entity)
                .unwrap_or_else(|| panic!("{name} carries a MeshFilter"));
            assert_eq!(filter.mesh.id(), mesh_id, "{name} references its own mesh");
            assert_eq!(
                filter.mesh.get().map(|loaded| loaded.vertex_count()),
                Some(mesh.vertex_count()),
                "{name} hydrates its real geometry from the import cache"
            );
            let renderer_component = renderer
                .app
                .world
                .get_component::<MeshRenderer>(entity)
                .unwrap_or_else(|| panic!("{name} carries a MeshRenderer"));
            assert_eq!(
                renderer_component.material.0, material_id,
                "{name} references its own material"
            );
            assert!(
                store.contains(renderer_component.material),
                "{name}'s material hydrates into the MaterialStore"
            );
        }
    }

    #[cfg(feature = "editor-package-acacia-animation")]
    #[test]
    fn canonical_fragment_hydrates_and_refreshes_animation_subassets() {
        const FRAGMENT_ROOT_SOURCE_ID: u128 = 0x910;
        const CONTROLLER_SOURCE_ID: u128 = 0x901;
        const MESH_SOURCE_ID: u128 = 0x902;

        let project = tempfile::tempdir().unwrap();
        let cache_root = project_import_cache_dir(project.path());
        let cache_dir = cache_root.join("desktop");
        std::fs::create_dir_all(&cache_dir).unwrap();

        let skeleton_id = AssetId::new();
        let skin_id = AssetId::new();
        let morph_id = AssetId::new();
        let clip_id = AssetId::new();
        let graph_id = AssetId::new();
        let skeleton = Skeleton::new(
            vec!["root".to_string()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![Mat4::IDENTITY],
        );
        let clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
        let skin = Skin {
            skeleton_id,
            influences: vec![SkinInfluence::default()],
        };
        let morph = MorphTargetData {
            vertex_count: 1,
            targets: vec![MorphTarget {
                name: "Smile".to_string(),
                position_deltas: vec![[0.0, 0.0, 0.0]],
                normal_deltas: vec![[0.0, 0.0, 0.0]],
            }],
        };
        for (id, bytes) in [
            (skeleton_id, bincode::serialize(&skeleton).unwrap()),
            (skin_id, bincode::serialize(&skin).unwrap()),
            (morph_id, bincode::serialize(&morph).unwrap()),
            (clip_id, bincode::serialize(&clip).unwrap()),
            (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
        ] {
            std::fs::write(cache_dir.join(format!("{id}.bin")), bytes).unwrap();
        }

        let fragment = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0x900),
                name: "animated".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                node_3d(
                    FRAGMENT_ROOT_SOURCE_ID,
                    "animated",
                    None,
                    toml::Table::new(),
                ),
                node_3d(
                    CONTROLLER_SOURCE_ID,
                    "Controller",
                    Some(FRAGMENT_ROOT_SOURCE_ID),
                    canonical_animation_controller_components(skeleton_id, graph_id, 1),
                ),
                node_3d(
                    MESH_SOURCE_ID,
                    "Mesh",
                    Some(CONTROLLER_SOURCE_ID),
                    canonical_animation_mesh_components(skin_id, morph_id, 1),
                ),
            ],
        };
        let fragment_asset_id = AssetId::new();
        std::fs::write(
            profile_cache_path(&cache_root, "desktop", fragment_asset_id),
            toml::to_string_pretty(&fragment).unwrap(),
        )
        .unwrap();
        let fragment_path = "assets/animated.glb#node.acacia";
        std::fs::write(
            project.path().join("assets.registry"),
            format!(
                "[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment_path}\"\ntype_name = \"Node\"\n"
            ),
        )
        .unwrap();

        let instance_root = Uuid::from_u128(0xF10);
        let mut instance = node_3d(0xF10, "animated", Some(0x1), toml::Table::new());
        instance.instance = Some(fragment_path.to_string());
        let world = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(0xAAB),
                name: "main".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![node_3d(0x1, "Root", None, toml::Table::new()), instance],
        };

        let mut renderer = ViewportRenderer::new(64, 64);
        renderer.set_project_root(project.path().to_path_buf());
        renderer.set_mesh_cache_dir(cache_dir.clone());
        renderer.reload_world(&world).unwrap();

        let entity_for = |renderer: &ViewportRenderer, source_id: u128| {
            let node_id =
                remap_descendant_id(instance_root, Uuid::from_u128(source_id)).to_string();
            renderer
                .entity_to_node
                .iter()
                .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity))
                .unwrap()
        };
        let controller = entity_for(&renderer, CONTROLLER_SOURCE_ID);
        let mesh = entity_for(&renderer, MESH_SOURCE_ID);
        assert_eq!(
            renderer
                .app
                .world
                .get_component::<SkeletonRef>(controller)
                .unwrap()
                .skeleton
                .get()
                .unwrap()
                .bone_count,
            1
        );
        assert!(renderer
            .app
            .world
            .get_component::<Animator3D>(controller)
            .unwrap()
            .graph_instance
            .graph
            .get()
            .is_some());
        assert!(renderer
            .app
            .world
            .get_component::<SkinRef>(mesh)
            .unwrap()
            .skin
            .get()
            .is_some());
        assert!(renderer
            .app
            .world
            .get_component::<MorphTargetRef>(mesh)
            .unwrap()
            .morphs
            .get()
            .is_some());

        let replacement = Skeleton::new(
            vec!["root".to_string(), "child".to_string()],
            vec![-1, 0],
            vec![BoneTransform::IDENTITY; 2],
            vec![Mat4::IDENTITY; 2],
        );
        let replacement_clip = AnimationClip3D::new(skeleton_id, 2.0, 30.0);
        std::fs::write(
            cache_dir.join(format!("{skeleton_id}.bin")),
            bincode::serialize(&replacement).unwrap(),
        )
        .unwrap();
        std::fs::write(
            cache_dir.join(format!("{clip_id}.bin")),
            bincode::serialize(&replacement_clip).unwrap(),
        )
        .unwrap();
        renderer.refresh_imported_assets(&[skeleton_id, clip_id], &[]);

        assert_eq!(
            renderer
                .app
                .world
                .get_component::<PoseOutput>(controller)
                .unwrap()
                .local_transforms
                .len(),
            2
        );
        assert_eq!(
            renderer
                .app
                .world
                .get_resource::<acacia_loader::AssetServer>()
                .unwrap()
                .get_handle::<AnimationClip3D>(clip_id)
                .unwrap()
                .get()
                .unwrap()
                .duration,
            2.0
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn world_asset_hydration_is_split_from_world_loading() {
        let viewport_root = include_str!("../viewport.rs");
        let world_loading = include_str!("world_loading.rs");
        let loading_exports = world_loading.split("#[cfg(test)]").next().unwrap();
        let hydration = include_str!("world_hydration.rs");

        assert!(
            viewport_root.contains("mod world_hydration;"),
            "viewport module graph must declare world_hydration"
        );
        for token in [
            "fn hydrate_loaded_world_assets",
            "hydrate_material_assets",
            "hydrate_mesh_assets",
        ] {
            assert!(
                hydration.contains(token),
                "world_hydration must own `{token}`"
            );
            assert!(
                !loading_exports.contains(token),
                "world_loading must not own `{token}`"
            );
        }
    }
}
