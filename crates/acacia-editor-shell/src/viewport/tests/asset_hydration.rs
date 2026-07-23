use super::*;
use std::path::Path;

fn create_target_cache_dir(cache_root: &Path) -> PathBuf {
    let target_dir =
        acacia_asset::target_cache_dir(cache_root, &acacia_asset::ImportTarget::default());
    std::fs::create_dir_all(&target_dir).unwrap();
    target_dir
}

fn configure_import_cache(renderer: &mut ViewportRenderer, cache_root: &Path) {
    renderer.set_import_cache(
        cache_root.to_path_buf(),
        acacia_asset::ImportTarget::default(),
    );
}

fn record_import_output(cache_root: &Path, id: AssetId, output_path: &Path, type_name: &str) {
    let manifest_path = acacia_asset::target_import_manifest_path(
        cache_root,
        &acacia_asset::ImportTarget::default(),
    );
    let mut manifest = if manifest_path.exists() {
        acacia_asset::ImportManifest::from_toml(&std::fs::read_to_string(&manifest_path).unwrap())
            .unwrap()
    } else {
        acacia_asset::ImportManifest::new()
    };
    manifest
        .upsert(acacia_asset::ImportRecord {
            source_path: format!("assets/{id}.source"),
            importer_id: "test.viewport".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: format!("input-{id}"),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: type_name.to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_file(output_path).unwrap(),
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    std::fs::write(manifest_path, manifest.to_toml().unwrap()).unwrap();
}

#[test]
fn set_world_loads_real_meshes_from_the_import_cache() {
    // End-to-end: a world node referencing a mesh asset whose ACM bytes sit in
    // the import cache must hydrate the real geometry.
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let mesh_id = AssetId::new();
    let sphere = sphere_mesh(32, 16);
    let expected = sphere.positions.len();
    std::fs::write(
        cache.join(format!("{mesh_id}.meshdata")),
        encode_mesh(&sphere),
    )
    .unwrap();
    record_import_output(
        dir.path(),
        mesh_id,
        &cache.join(format!("{mesh_id}.meshdata")),
        "Mesh",
    );

    // Author one node with a MeshFilter3D pointing at that asset.
    let mut mesh_fields = acacia_binary::Table::new();
    mesh_fields.insert(
        "Mesh".to_string(),
        acacia_binary::Value::String(mesh_id.to_string()),
    );
    let mut components = acacia_binary::Table::new();
    components.insert(
        "MeshFilter3D".to_string(),
        acacia_binary::Value::Table(mesh_fields),
    );
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Cube".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Default::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();

    let loaded: Vec<usize> = renderer
        .app
        .world
        .iter_all_instances::<MeshFilter>()
        .iter()
        .filter_map(|(_, filter)| filter.mesh.get().map(|mesh| mesh.positions.len()))
        .collect();
    assert!(
        loaded.contains(&expected),
        "expected the real {expected}-vertex sphere to load, got {loaded:?}"
    );
}

#[test]
fn fingerprint_refresh_replaces_a_loaded_mesh_with_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let mesh_id = AssetId::new();
    let first = cube_mesh();
    let second = sphere_mesh(32, 16);
    std::fs::write(
        cache.join(format!("{mesh_id}.meshdata")),
        encode_mesh(&first),
    )
    .unwrap();
    let mesh_path = cache.join(format!("{mesh_id}.meshdata"));
    record_import_output(dir.path(), mesh_id, &mesh_path, "Mesh");

    let mut mesh_fields = acacia_binary::Table::new();
    mesh_fields.insert(
        "Mesh".to_string(),
        acacia_binary::Value::String(mesh_id.to_string()),
    );
    let mut components = acacia_binary::Table::new();
    components.insert(
        "MeshFilter3D".to_string(),
        acacia_binary::Value::Table(mesh_fields),
    );
    let world = test_world(vec![NodeData {
        id: Uuid::new_v4(),
        name: "Mesh".to_string(),
        order: 0,
        parent: None,
        dimension: Some("3d".to_string()),
        transform_3d: Some(Default::default()),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }]);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();
    let vertex_counts = |renderer: &ViewportRenderer| {
        renderer
            .world_entities
            .iter()
            .filter_map(|entity| {
                renderer
                    .app
                    .world
                    .get_component::<MeshFilter>(*entity)
                    .and_then(|filter| filter.mesh.get())
                    .map(|mesh| mesh.vertex_count())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(vertex_counts(&renderer), vec![first.vertex_count()]);

    std::fs::write(&mesh_path, encode_mesh(&second)).unwrap();
    record_import_output(dir.path(), mesh_id, &mesh_path, "Mesh");
    let refreshed = renderer.refresh_imported_assets(&[mesh_id], &[]).unwrap();

    assert_eq!(refreshed.meshes, 1);
    assert_eq!(vertex_counts(&renderer), vec![second.vertex_count()]);
    renderer.app.world.swap_events();
    let events = renderer.app.world.read_events::<AssetEvent>().unwrap();
    assert!(events
        .iter()
        .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == mesh_id)));
}

#[test]
fn base_mesh_refresh_invalidates_and_reloads_embedded_lod_subassets() {
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let mesh_id = AssetId::new();
    let lod_id = AssetId::subasset(mesh_id, "lod/0");
    let first_lod = plane_mesh();
    let second_lod = sphere_mesh(12, 6);
    let mut first = cube_mesh();
    first.lods = vec![LodLevel {
        mesh: first_lod.clone(),
        screen_threshold: 0.5,
    }];
    let mut second = cube_mesh();
    second.lods = vec![LodLevel {
        mesh: second_lod.clone(),
        screen_threshold: 0.5,
    }];
    let mesh_path = cache.join(format!("{mesh_id}.meshdata"));
    std::fs::write(&mesh_path, encode_mesh(&first)).unwrap();
    record_import_output(dir.path(), mesh_id, &mesh_path, "Mesh");

    let mut mesh_fields = acacia_binary::Table::new();
    mesh_fields.insert(
        "Mesh".to_string(),
        acacia_binary::Value::String(mesh_id.to_string()),
    );
    let mut components = acacia_binary::Table::new();
    components.insert(
        "MeshFilter3D".to_string(),
        acacia_binary::Value::Table(mesh_fields),
    );
    let world = test_world(vec![NodeData {
        id: Uuid::new_v4(),
        name: "Mesh".to_string(),
        order: 0,
        parent: None,
        dimension: Some("3d".to_string()),
        transform_3d: Some(Default::default()),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }]);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();
    let lod_vertex_count = |renderer: &ViewportRenderer| {
        renderer
            .world_entities
            .iter()
            .find_map(|entity| {
                renderer
                    .app
                    .world
                    .get_component::<MeshFilter>(*entity)
                    .and_then(|filter| filter.lod_meshes.first())
                    .and_then(Handle::get)
                    .map(|mesh| mesh.vertex_count())
            })
            .unwrap()
    };
    assert_eq!(lod_vertex_count(&renderer), first_lod.vertex_count());

    std::fs::write(&mesh_path, encode_mesh(&second)).unwrap();
    record_import_output(dir.path(), mesh_id, &mesh_path, "Mesh");
    renderer.refresh_imported_assets(&[mesh_id], &[]).unwrap();
    assert_eq!(lod_vertex_count(&renderer), second_lod.vertex_count());

    renderer.app.world.swap_events();
    let events = renderer.app.world.read_events::<AssetEvent>().unwrap();
    assert!(events
        .iter()
        .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == lod_id)));
}

/// A scaffold-style untextured unlit material, the shape `default.acaciadata`
/// carries.
const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlit\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

fn material_artifact(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value)
}

fn texture_artifact_1x1(pixel: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ATEX");
    bytes.extend_from_slice(&acacia_image::ATEX_V1.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&acacia_image::ImageFormat::Rgba8.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&pixel);
    bytes
}

/// Author a one-node world whose `MeshRenderer3D` references `material_id`.
fn world_with_material_renderer(material_id: AssetId) -> NodeFile {
    let mut renderer_fields = acacia_binary::Table::new();
    renderer_fields.insert(
        "Material".to_string(),
        acacia_binary::Value::String(material_id.to_string()),
    );
    let mut components = acacia_binary::Table::new();
    components.insert(
        "MeshRenderer3D".to_string(),
        acacia_binary::Value::Table(renderer_fields),
    );
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Cube".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Default::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

#[test]
fn set_world_hydrates_materials_from_the_import_cache() {
    // A material whose `.acaciadata` bytes sit in the import cache must reach
    // the `MaterialStore` without any built runtime catalog.
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let material_id = AssetId::new();
    let material_path = cache.join(format!("{material_id}.materialdata"));
    let material_bytes = material_artifact(DEFAULT_UNLIT_ACACIADATA);
    std::fs::write(&material_path, &material_bytes).unwrap();
    record_import_output(dir.path(), material_id, &material_path, "Material");

    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore");
    assert!(
        store.contains(MaterialId(material_id)),
        "material should hydrate from the import cache"
    );
    let material = store
        .get::<UnlitMaterial>(MaterialId(material_id))
        .expect("default.acaciadata routes to the unlit draw list");
    assert_eq!(material.base_color, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn fingerprint_refresh_replaces_a_loaded_material_with_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let material_id = AssetId::new();
    let material_path = cache.join(format!("{material_id}.materialdata"));
    std::fs::write(
        &material_path,
        material_artifact("type = \"acacia.material.unlit\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n"),
    )
    .unwrap();
    record_import_output(dir.path(), material_id, &material_path, "Material");

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer
        .set_world(&world_with_material_renderer(material_id))
        .unwrap();
    let grid_material = renderer
        .app
        .world
        .get_component::<MeshRenderer>(renderer.grid_entity)
        .unwrap()
        .material;
    let color = |renderer: &ViewportRenderer| {
        renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<UnlitMaterial>(MaterialId(material_id))
            .unwrap()
            .base_color
    };
    assert_eq!(color(&renderer), [0.0, 0.0, 1.0, 1.0]);

    std::fs::write(
        &material_path,
        material_artifact("type = \"acacia.material.unlit\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n"),
    )
    .unwrap();
    record_import_output(dir.path(), material_id, &material_path, "Material");
    let refreshed = renderer
        .refresh_imported_assets(&[material_id], &[])
        .unwrap();

    assert_eq!(refreshed.materials, 1);
    assert_eq!(color(&renderer), [1.0, 0.0, 0.0, 1.0]);
    assert!(renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .unwrap()
        .contains(grid_material));
}

#[test]
fn corrupt_changed_texture_drops_the_previously_loaded_image() {
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_path = cache.join(format!("{material_id}.materialdata"));
    std::fs::write(&material_path, material_artifact(&format!(
            "type = \"acacia.material.pbr\"\nbase_color = [1.0, 1.0, 1.0, 1.0]\nalbedo_texture = \"{texture_id}\"\n"
        )))
    .unwrap();
    let texture_path = cache.join(format!("{texture_id}.texturedata"));
    std::fs::write(&texture_path, texture_artifact_1x1([20, 40, 60, 255])).unwrap();
    record_import_output(dir.path(), material_id, &material_path, "Material");
    record_import_output(dir.path(), texture_id, &texture_path, "Texture");

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer
        .set_world(&world_with_material_renderer(material_id))
        .unwrap();
    let texture_loaded = |renderer: &ViewportRenderer| {
        renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .unwrap()
            .material(MaterialId(material_id))
            .unwrap()
            .base_texture()
            .unwrap()
            .get()
            .is_some()
    };
    assert!(texture_loaded(&renderer));

    std::fs::write(&texture_path, b"not an image").unwrap();
    record_import_output(dir.path(), texture_id, &texture_path, "Texture");
    renderer
        .refresh_imported_assets(&[texture_id], &[])
        .unwrap();

    assert!(
        !texture_loaded(&renderer),
        "a failed dependency refresh must not retain the old loaded texture"
    );
}

#[test]
fn fingerprint_refresh_evicts_an_unreferenced_material_before_a_future_reload() {
    let dir = tempfile::tempdir().unwrap();
    let cache = create_target_cache_dir(dir.path());
    let material_id = AssetId::new();
    let material_path = cache.join(format!("{material_id}.materialdata"));
    std::fs::write(
        &material_path,
        material_artifact("type = \"acacia.material.unlit\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n"),
    )
    .unwrap();
    record_import_output(dir.path(), material_id, &material_path, "Material");
    let material_world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, dir.path());
    renderer.set_world(&material_world).unwrap();
    renderer
        .reload_world(&test_world(vec![node_3d(Uuid::new_v4(), [0.0; 3])]))
        .unwrap();
    assert!(
        !renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .unwrap()
            .contains(MaterialId(material_id)),
        "replacing the world should evict direct-hydrated materials it no longer references"
    );

    std::fs::write(
        &material_path,
        material_artifact("type = \"acacia.material.unlit\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n"),
    )
    .unwrap();
    record_import_output(dir.path(), material_id, &material_path, "Material");
    renderer
        .refresh_imported_assets(&[material_id], &[])
        .unwrap();
    assert!(!renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .unwrap()
        .contains(MaterialId(material_id)));

    renderer.reload_world(&material_world).unwrap();
    let material = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .unwrap()
        .get::<UnlitMaterial>(MaterialId(material_id))
        .unwrap();
    assert_eq!(material.base_color, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn exact_import_output_wins_over_the_acaciadata_source() {
    let project = tempfile::tempdir().unwrap();
    let cache_root = acacia_asset::project_import_cache_dir(project.path());
    let cache = acacia_asset::target_cache_dir(&cache_root, &acacia_asset::ImportTarget::default());
    std::fs::create_dir_all(&cache).unwrap();

    let material_id = AssetId::new();
    let material_rel = "assets/materials/default.acaciadata";
    let material_abs = project.path().join(material_rel);
    std::fs::create_dir_all(material_abs.parent().unwrap()).unwrap();
    std::fs::write(
        &material_abs,
        "type = \"acacia.material.unlit\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n",
    )
    .unwrap();

    let registry = format!(
        "schema = 2\n\n[[assets]]\nid = \"{material_id}\"\npath = \"{material_rel}\"\nkey = \"project://{material_rel}\"\ntype_name = \"Material\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
    );
    std::fs::write(project.path().join("assets.registry"), registry).unwrap();

    let imported_path = cache.join("compiled-material.payload");
    std::fs::write(
        &imported_path,
        material_artifact("type = \"acacia.material.unlit\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n"),
    )
    .unwrap();
    record_import_output(&cache_root, material_id, &imported_path, "Material");

    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_cache(&mut renderer, &cache_root);
    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_world(&world).unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore");
    assert!(
        store.contains(MaterialId(material_id)),
        "material should hydrate from its exact import output"
    );
    let material = store.get::<UnlitMaterial>(MaterialId(material_id)).unwrap();
    assert_eq!(material.base_color, [1.0, 0.0, 0.0, 1.0]);
}
