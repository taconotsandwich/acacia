use super::*;

fn model(id: &str, fp: &str, path: &str) -> AssetEntry {
    AssetEntry::new(id, "hero", "acacia.asset.model", path).with_import_action_sha256(fp)
}

fn node(path: &str) -> AssetEntry {
    AssetEntry::new("node", "hero", "acacia.node.nodeasset", path)
}

#[test]
fn only_models_with_a_node_sibling_are_renderable() {
    let assets = vec![
        model("m1", "fp", "assets/hero.fbx"),
        node("assets/hero.fbx#node.acacia"),
        // Bare mesh with no sibling: not renderable (would draw blank).
        model("m2", "fp", "assets/bare.glb"),
        // A texture is never a thumbnail target.
        AssetEntry::new("t", "albedo", "acacia.image.texture", "assets/albedo.png"),
    ];
    let targets = renderable_thumbnail_targets(&assets);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].asset_id, "m1");
    assert_eq!(targets[0].instance_path, "assets/hero.fbx#node.acacia");
}

#[test]
fn stale_mesh_kind_dispatches_like_model() {
    // The unified importer reports "acacia.asset.model", but a stale build-layer entry may
    // still say "acacia.mesh.mesh"; both are renderable when the sibling exists.
    let assets = vec![
        AssetEntry::new("m", "hero", "acacia.mesh.mesh", "assets/hero.fbx"),
        node("assets/hero.fbx#node.acacia"),
    ];
    assert_eq!(renderable_thumbnail_targets(&assets).len(), 1);
}

#[test]
fn enqueue_skips_cached_and_deduplicates() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
        model("m2", "fp", "assets/b.fbx"),
        node("assets/b.fbx#node.acacia"),
    ];
    let targets = renderable_thumbnail_targets(&assets);

    // m1 already has a render; only m2 is enqueued.
    let cached: HashSet<ThumbnailKey> = [("m1".to_string(), "fp".to_string())].into();
    queue.enqueue_missing(&targets, |key| cached.contains(key));
    assert_eq!(queue.pending_ids(), vec!["m2".to_string()]);

    // A second pass does not double-enqueue m2 (already queued).
    queue.enqueue_missing(&targets, |key| cached.contains(key));
    assert_eq!(queue.pending_ids(), vec!["m2".to_string()]);
}

#[test]
fn failed_keys_are_not_retried_until_the_action_digest_changes() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp1", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
    ];
    let targets = renderable_thumbnail_targets(&assets);
    queue.enqueue_missing(&targets, |_| false);
    let target = queue.pending.pop_front().unwrap();
    mark_failed(&mut queue.queued, &mut queue.failed, &target, "boom".into());

    // Same action digest: the failed model is not re-enqueued (no retry-loop).
    queue.enqueue_missing(&targets, |_| false);
    assert!(queue.pending.is_empty());

    // A reimport (new action digest => new key) clears the failure and retries.
    let reimported = vec![
        model("m1", "fp2", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
    ];
    let reimported = renderable_thumbnail_targets(&reimported);
    queue.enqueue_missing(&reimported, |_| false);
    assert_eq!(queue.pending_ids(), vec!["m1".to_string()]);
}

#[test]
fn invalidating_imported_content_drops_all_queue_state_and_rescans_immediately() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp1", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
        model("m2", "fp2", "assets/b.fbx"),
        node("assets/b.fbx#node.acacia"),
    ];
    let targets = renderable_thumbnail_targets(&assets);
    queue.enqueue_missing(&targets, |_| false);
    queue.failed.insert(("old".to_string(), "fp".to_string()));
    queue.last_rescan = Some(Instant::now());

    queue.invalidate_all();

    assert!(queue.pending.is_empty());
    assert!(queue.queued.is_empty());
    assert!(queue.failed.is_empty());
    assert!(queue.last_rescan.is_none());
}

#[test]
fn enqueue_returns_the_live_key_set_for_eviction() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
    ];
    let targets = renderable_thumbnail_targets(&assets);
    let live = queue.enqueue_missing(&targets, |_| false);
    assert!(live.contains(&("m1".to_string(), "fp".to_string())));
    assert_eq!(live.len(), 1);
}
#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
mod gpu_tests {
    use super::super::super::super::viewport_preview::{
        thumbnail_camera_node, thumbnail_light_node, thumbnail_preview_world,
    };
    use super::super::super::super::viewport_startup::summarize;
    use super::super::super::THUMBNAIL_RENDER_SIZE;
    use super::*;
    use acacia_asset::{
        hash_bytes, AssetRegistry, ImportRecord, ImportTarget, ManifestOutput, ProjectImportStore,
    };
    use acacia_core::AssetId;
    use acacia_mesh::{cube_mesh, encode_mesh};
    use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
    use std::time::Duration;
    use uuid::Uuid;

    fn default_unlit_material() -> Vec<u8> {
        let mut material = acacia_binary::Table::new();
        material.insert(
            "type".to_string(),
            acacia_binary::Value::String("acacia.material.unlitmaterial".to_string()),
        );
        material.insert(
            "base_color".to_string(),
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(1.0),
                acacia_binary::Value::Float(1.0),
                acacia_binary::Value::Float(1.0),
                acacia_binary::Value::Float(1.0),
            ]),
        );
        material.insert(
            "alpha_mode".to_string(),
            acacia_binary::Value::String("opaque".to_string()),
        );
        acacia_binary::binary_value::encode(&acacia_binary::Value::Table(material))
    }

    fn editor_renderer() -> Option<ViewportRenderer> {
        let gpu = crate::viewport_world::shared_test_gpu()?;
        Some(ViewportRenderer::new_with_gpu(
            THUMBNAIL_RENDER_SIZE,
            THUMBNAIL_RENDER_SIZE,
            gpu,
        ))
    }

    fn write_fragment_manifest(
        project_root: &std::path::Path,
        source_id: AssetId,
        asset_id: AssetId,
        bytes: &[u8],
    ) {
        write_manifest_output(
            project_root,
            "assets/hero.glb",
            source_id,
            asset_id,
            Some("node.acacia"),
            "acacia.asset.model",
            "acacia.node.nodeasset",
            bytes,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn write_manifest_output(
        project_root: &std::path::Path,
        source_path: &str,
        source_id: AssetId,
        asset_id: AssetId,
        subasset: Option<&str>,
        primary_type_name: &str,
        type_name: &str,
        bytes: &[u8],
    ) {
        let target = ImportTarget::default();
        let mut write = ProjectImportStore::begin_write(project_root).unwrap();
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join(format!("{asset_id}.bin"));
        std::fs::write(&staged, bytes).unwrap();
        let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
        let output = prepared.outputs().next().unwrap();
        let object_sha256 = output.object_sha256().clone();
        let outputs = match subasset {
            Some(fragment) => {
                assert_eq!(asset_id, AssetId::subasset(source_id, fragment));
                vec![
                    ManifestOutput {
                        asset_id: source_id,
                        subasset: None,
                        type_name: primary_type_name.to_string(),
                        object_sha256: object_sha256.clone(),
                        dependencies: Vec::new(),
                    },
                    ManifestOutput {
                        asset_id,
                        subasset: Some(fragment.to_string()),
                        type_name: type_name.to_string(),
                        object_sha256,
                        dependencies: Vec::new(),
                    },
                ]
            }
            None => {
                assert_eq!(asset_id, source_id);
                vec![ManifestOutput {
                    asset_id,
                    subasset: None,
                    type_name: type_name.to_string(),
                    object_sha256,
                    dependencies: Vec::new(),
                }]
            }
        };
        write
            .manifest_mut(&target)
            .upsert(ImportRecord {
                action: acacia_asset::ImportActionIdentity::new(
                    acacia_asset::ImportPrimaryInput::new(
                        source_id,
                        acacia_asset::AssetKey::project(source_path).unwrap(),
                        hash_bytes(bytes),
                    )
                    .unwrap(),
                    Vec::new(),
                    Vec::new(),
                    acacia_asset::ImporterSettings::empty(),
                    target.clone(),
                    acacia_asset::ImporterActionIdentity::new(
                        "test.model",
                        "1",
                        "test",
                        "test-package",
                        "acacia-test-engine",
                        acacia_asset::ImporterImplementation::BuiltIn,
                    )
                    .unwrap(),
                )
                .unwrap(),
                outputs,
            })
            .unwrap();
        write.publish_savepoint(prepared).unwrap();
        write.commit().unwrap();
    }

    fn mesh_node(root_id: Uuid, mesh_id: AssetId, material_id: AssetId) -> NodeData {
        let mut mesh_fields = acacia_binary::Table::new();
        mesh_fields.insert(
            "Mesh".to_string(),
            acacia_binary::Value::String(mesh_id.to_string()),
        );
        let mut renderer_fields = acacia_binary::Table::new();
        renderer_fields.insert(
            "Material".to_string(),
            acacia_binary::Value::String(material_id.to_string()),
        );
        let mut components = acacia_binary::Table::new();
        components.insert(
            "MeshFilter3D".to_string(),
            acacia_binary::Value::Table(mesh_fields),
        );
        components.insert(
            "MeshRenderer3D".to_string(),
            acacia_binary::Value::Table(renderer_fields),
        );
        NodeData {
            id: Uuid::new_v4(),
            name: "Model".to_string(),
            order: 1,
            parent: Some(root_id),
            dimension: Some("3d".to_string()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }
    }

    /// End-to-end GPU coverage: the framed thumbnail world (a real mesh + unlit
    /// material under `thumbnail_camera_node`/`thumbnail_light_node`) rendered
    /// through `render_runtime` must produce a non-blank frame. Exercises the
    /// editor-selected RHI readback path. Skips cleanly if no GPU device is available.
    #[test]
    fn framed_model_thumbnail_renders_non_blank() {
        let Some(mut renderer) = editor_renderer() else {
            return;
        };

        let dir = tempfile::tempdir().unwrap();
        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let mesh = cube_mesh();
        write_manifest_output(
            dir.path(),
            &format!("assets/{mesh_id}.source"),
            mesh_id,
            mesh_id,
            None,
            "acacia.mesh.mesh",
            "acacia.mesh.mesh",
            &encode_mesh(&mesh),
        );
        write_manifest_output(
            dir.path(),
            &format!("assets/{material_id}.source"),
            material_id,
            material_id,
            None,
            "Material",
            "Material",
            &default_unlit_material(),
        );

        let root_asset = AssetId::new();
        let root_id = root_asset.uuid();
        let world = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Thumbnail".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                NodeData {
                    id: root_id,
                    name: "Root".to_string(),
                    order: 0,
                    parent: None,
                    dimension: Some("3d".to_string()),
                    transform_3d: Some(TransformData3D::default()),
                    transform_2d: None,
                    components: acacia_binary::Table::new(),
                    scripts: acacia_binary::Table::new(),
                    refs: Default::default(),
                    instance: None,
                    overrides: None,
                },
                mesh_node(root_id, mesh_id, material_id),
                thumbnail_light_node(root_asset),
                thumbnail_camera_node(root_asset, mesh.bounds.min, mesh.bounds.max),
            ],
        };

        renderer
            .set_project_import_store(dir.path().to_path_buf(), ImportTarget::default())
            .unwrap();
        renderer.reload_runtime_world(&world).unwrap();

        // Mirror the production capture point exactly: render `THUMBNAIL_SETTLE_FRAMES`
        // Game View frames and capture the last one, proving the settle count is
        // enough for the model's GPU uploads to land before the thumbnail is read.
        let mut frame = Vec::new();
        for _ in 0..THUMBNAIL_SETTLE_FRAMES {
            renderer.render_runtime();
            frame = renderer
                .wait_for_pending_readback(Duration::from_secs(5))
                .expect("headless readback should complete within the timeout");
        }

        let (non_blank, mean) = summarize(&frame);
        assert!(
            non_blank,
            "a framed model thumbnail should render visible geometry (mean luma {mean})"
        );
    }

    /// The importer-emitted sub-asset node file a `#node.acacia` fragment
    /// resolves to: a single root carrying the model's real mesh + material.
    fn imported_mesh_subasset(mesh_id: AssetId, material_id: AssetId) -> NodeFile {
        let mut mesh_fields = acacia_binary::Table::new();
        mesh_fields.insert(
            "Mesh".to_string(),
            acacia_binary::Value::String(mesh_id.to_string()),
        );
        let mut renderer_fields = acacia_binary::Table::new();
        renderer_fields.insert(
            "Material".to_string(),
            acacia_binary::Value::String(material_id.to_string()),
        );
        let mut components = acacia_binary::Table::new();
        components.insert(
            "MeshFilter3D".to_string(),
            acacia_binary::Value::Table(mesh_fields),
        );
        components.insert(
            "MeshRenderer3D".to_string(),
            acacia_binary::Value::Table(renderer_fields),
        );
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "hero".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "hero".to_string(),
                order: 0,
                parent: None,
                dimension: Some("3d".to_string()),
                transform_3d: Some(TransformData3D::default()),
                transform_2d: None,
                components,
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        }
    }

    /// End-to-end GPU coverage of the production thumbnail path for an *imported*
    /// model: the framed preview world is built by `thumbnail_preview_world` with
    /// the model's `#node.acacia` fragment path, whose bytes live in the project
    /// import store. Loading it through `reload_runtime_world` must expand the
    /// fragment instance (the fix under test) so the real mesh renders non-blank.
    /// Skips cleanly if no GPU device is available.
    #[test]
    fn framed_fragment_instance_thumbnail_renders_non_blank() {
        let Some(mut renderer) = editor_renderer() else {
            return;
        };

        let project = tempfile::tempdir().unwrap();

        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let mesh = cube_mesh();
        write_manifest_output(
            project.path(),
            &format!("assets/{mesh_id}.source"),
            mesh_id,
            mesh_id,
            None,
            "acacia.mesh.mesh",
            "acacia.mesh.mesh",
            &encode_mesh(&mesh),
        );
        write_manifest_output(
            project.path(),
            &format!("assets/{material_id}.source"),
            material_id,
            material_id,
            None,
            "Material",
            "Material",
            &default_unlit_material(),
        );

        // Publish the imported sub-asset node file and registry identity exactly
        // as the model import pipeline would.
        let source_id = AssetId::new();
        let subasset_id = AssetId::subasset(source_id, "node.acacia");
        let fragment_bytes =
            acacia_node::binary::write_binary(&imported_mesh_subasset(mesh_id, material_id))
                .unwrap();
        write_fragment_manifest(project.path(), source_id, subasset_id, &fragment_bytes);
        let fragment = "assets/hero.glb#node.acacia";
        let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
        *write.registry_mut() = AssetRegistry::from_toml(&format!(
                "schema = 2\n\n[[assets]]\nid = \"{source_id}\"\npath = \"assets/hero.glb\"\nkey = \"project://assets/hero.glb\"\ntype_name = \"acacia.asset.model\"\n\n[assets.importer]\nimporter_id = \"gltf\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"{fragment}\"\nkey = \"project://{fragment}\"\ntype_name = \"acacia.node.nodeasset\"\n"
            ))
            .unwrap();
        write.commit().unwrap();

        renderer.set_project_root(project.path().to_path_buf());
        renderer
            .set_project_import_store(project.path().to_path_buf(), ImportTarget::default())
            .unwrap();

        let bounds = (mesh.bounds.min, mesh.bounds.max);
        let framed = thumbnail_preview_world(fragment, Some(bounds));
        renderer
            .reload_runtime_world(&framed)
            .expect("the imported-model fragment instance must expand and load");

        let mut frame = Vec::new();
        for _ in 0..THUMBNAIL_SETTLE_FRAMES {
            renderer.render_runtime();
            frame = renderer
                .wait_for_pending_readback(Duration::from_secs(5))
                .expect("headless readback should complete within the timeout");
        }

        let (non_blank, mean) = summarize(&frame);
        assert!(
            non_blank,
            "a fragment-instanced model thumbnail should render visible geometry (mean luma {mean})"
        );
    }
}
