use super::*;

fn model(id: &str, fp: &str, path: &str) -> AssetEntry {
    AssetEntry::new(id, "hero", "Model", path).with_import_fingerprint(fp)
}

fn node(path: &str) -> AssetEntry {
    AssetEntry::new("node", "hero", "Node", path)
}

#[test]
fn only_models_with_a_node_sibling_are_renderable() {
    let assets = vec![
        model("m1", "fp", "assets/hero.fbx"),
        node("assets/hero.fbx#node.acacia"),
        // Bare mesh with no sibling: not renderable (would draw blank).
        model("m2", "fp", "assets/bare.glb"),
        // A texture is never a thumbnail target.
        AssetEntry::new("t", "albedo", "Texture", "assets/albedo.png"),
    ];
    let targets = renderable_thumbnail_targets(&assets);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].asset_id, "m1");
    assert_eq!(targets[0].instance_path, "assets/hero.fbx#node.acacia");
}

#[test]
fn stale_mesh_kind_dispatches_like_model() {
    // The unified importer reports "Model", but a stale build-layer entry may
    // still say "Mesh"; both are renderable when the sibling exists.
    let assets = vec![
        AssetEntry::new("m", "hero", "Mesh", "assets/hero.fbx"),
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
fn failed_keys_are_not_retried_until_the_fingerprint_changes() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp1", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
    ];
    let targets = renderable_thumbnail_targets(&assets);
    queue.enqueue_missing(&targets, |_| false);
    let target = queue.pending.pop_front().unwrap();
    mark_failed(&mut queue.queued, &mut queue.failed, &target, "boom".into());

    // Same fingerprint: the failed model is not re-enqueued (no retry-loop).
    queue.enqueue_missing(&targets, |_| false);
    assert!(queue.pending.is_empty());

    // A reimport (new fingerprint => new key) clears the failure and retries.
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
#[cfg(all(test, feature = "editor-package-acacia-render"))]
mod gpu_tests {
    use super::super::super::super::viewport_preview::{
        thumbnail_camera_node, thumbnail_light_node, thumbnail_preview_world,
    };
    use super::super::super::super::viewport_startup::summarize;
    use super::super::super::THUMBNAIL_RENDER_SIZE;
    use super::*;
    use acacia_asset::{profile_cache_path, project_import_cache_dir};
    use acacia_core::AssetId;
    use acacia_mesh::{cube_mesh, encode_mesh};
    use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData};
    use std::time::Duration;
    use uuid::Uuid;

    /// A scaffold-style untextured unlit material (renders non-blank regardless
    /// of lighting), mirroring the shape `default.acaciadata` carries.
    const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlit\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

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
            transform_3d: Some(Transform3DData::default()),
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
    /// real Metal readback path here. Skips cleanly if no GPU device is available.
    #[test]
    fn framed_model_thumbnail_renders_non_blank() {
        let mut renderer = ViewportRenderer::new(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE);
        if !renderer.gpu_ready() {
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let mesh = cube_mesh();
        std::fs::write(
            dir.path().join(format!("{mesh_id}.bin")),
            encode_mesh(&mesh),
        )
        .unwrap();
        std::fs::write(
            dir.path().join(format!("{material_id}.bin")),
            DEFAULT_UNLIT_ACACIADATA,
        )
        .unwrap();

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
                    transform_3d: Some(Transform3DData::default()),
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

        renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
                transform_3d: Some(Transform3DData::default()),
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
    /// the model's `#node.acacia` fragment path, whose bytes live only in the
    /// import cache. Loading it through `reload_runtime_world` must expand the
    /// fragment instance (the fix under test) so the real mesh renders non-blank.
    /// Skips cleanly if no GPU device is available.
    #[test]
    fn framed_fragment_instance_thumbnail_renders_non_blank() {
        let mut renderer = ViewportRenderer::new(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE);
        if !renderer.gpu_ready() {
            return;
        }

        let project = tempfile::tempdir().unwrap();
        // The per-profile import cache doubles as the renderer's mesh cache dir.
        let cache_dir = project_import_cache_dir(project.path()).join("desktop");
        std::fs::create_dir_all(&cache_dir).unwrap();

        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let mesh = cube_mesh();
        std::fs::write(cache_dir.join(format!("{mesh_id}.bin")), encode_mesh(&mesh)).unwrap();
        std::fs::write(
            cache_dir.join(format!("{material_id}.bin")),
            DEFAULT_UNLIT_ACACIADATA,
        )
        .unwrap();

        // Plant the imported sub-asset node file at its import-cache path and
        // register its fragment path, exactly as the model import pipeline would.
        let subasset_id = AssetId::new();
        std::fs::write(
            profile_cache_path(
                &project_import_cache_dir(project.path()),
                "desktop",
                subasset_id,
            ),
            toml::to_string_pretty(&imported_mesh_subasset(mesh_id, material_id)).unwrap(),
        )
        .unwrap();
        let fragment = "assets/hero.glb#node.acacia";
        std::fs::write(
            project.path().join("assets.registry"),
            format!(
                "schema = 1\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"{fragment}\"\nkey = \"project://{fragment}\"\ntype_name = \"Node\"\n"
            ),
        )
        .unwrap();

        renderer.set_project_root(project.path().to_path_buf());
        renderer.set_mesh_cache_dir(cache_dir);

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
