use super::*;
use acacia_ecs::IncludeInactive;
use std::path::Path;

pub(super) fn configure_import_store(renderer: &mut ViewportRenderer, project_root: &Path) {
    renderer
        .set_project_import_store(
            project_root.to_path_buf(),
            acacia_asset::ImportTarget::default(),
        )
        .unwrap();
}

pub(super) fn record_import_output(
    project_root: &Path,
    id: AssetId,
    bytes: &[u8],
    type_name: &str,
) {
    let target = acacia_asset::ImportTarget::default();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    let outputs = vec![acacia_asset::ManifestOutput {
        asset_id: id,
        subasset: None,
        type_name: type_name.to_string(),
        object_sha256,
        dependencies: Vec::new(),
    }];
    crate::test_import_registry::register_outputs(
        write.registry_mut(),
        &format!("assets/{id}.source"),
        &outputs,
    );
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    id,
                    acacia_asset::AssetKey::project(format!("assets/{id}.source")).unwrap(),
                    acacia_asset::hash_bytes(bytes),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.viewport",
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

#[test]
fn set_world_loads_real_meshes_from_the_project_import_store() {
    // End-to-end: a world node referencing a mesh asset whose ACM bytes sit in
    // the project import store must hydrate the real geometry.
    let dir = tempfile::tempdir().unwrap();
    let mesh_id = AssetId::new();
    let sphere = sphere_mesh(32, 16);
    let expected = sphere.positions.len();
    record_import_output(
        dir.path(),
        mesh_id,
        &encode_mesh(&sphere).unwrap(),
        "acacia.mesh.mesh",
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
            name: "Cube".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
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
    configure_import_store(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();

    let mut loaded = Vec::new();
    renderer
        .app
        .world
        .for_each_instance::<MeshFilter3D>(IncludeInactive, |_, filter| {
            if let Some(mesh) = filter.mesh.get() {
                loaded.push(mesh.positions.len());
            }
        });
    assert!(
        loaded.contains(&expected),
        "expected the real {expected}-vertex sphere to load, got {loaded:?}"
    );
}

#[test]
fn action_digest_refresh_replaces_a_loaded_mesh_with_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let mesh_id = AssetId::new();
    let first = cube_mesh();
    let second = sphere_mesh(32, 16);
    record_import_output(
        dir.path(),
        mesh_id,
        &encode_mesh(&first).unwrap(),
        "acacia.mesh.mesh",
    );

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
        name: "Mesh".into(),
        order: 0,
        parent: None,
        dimension: Some("3d".into()),
        transform_3d: Some(Default::default()),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }]);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();
    let vertex_counts = |renderer: &ViewportRenderer| {
        renderer
            .world_entities
            .iter()
            .filter_map(|entity| {
                renderer
                    .app
                    .world
                    .get_component::<MeshFilter3D>(*entity)
                    .and_then(|filter| filter.mesh.get())
                    .map(|mesh| mesh.vertex_count())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(vertex_counts(&renderer), vec![first.vertex_count()]);

    record_import_output(
        dir.path(),
        mesh_id,
        &encode_mesh(&second).unwrap(),
        "acacia.mesh.mesh",
    );
    let refreshed = renderer.refresh_imported_assets(&[mesh_id], &[]).unwrap();

    assert_eq!(refreshed.meshes, 1);
    assert_eq!(vertex_counts(&renderer), vec![second.vertex_count()]);
    renderer.app.world.swap_events();
    let events = renderer.app.world.read_events::<AssetEvent>().unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == mesh_id))
    );
}

#[test]
fn base_mesh_refresh_invalidates_and_reloads_embedded_lod_subassets() {
    let dir = tempfile::tempdir().unwrap();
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
    record_import_output(
        dir.path(),
        mesh_id,
        &encode_mesh(&first).unwrap(),
        "acacia.mesh.mesh",
    );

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
        name: "Mesh".into(),
        order: 0,
        parent: None,
        dimension: Some("3d".into()),
        transform_3d: Some(Default::default()),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }]);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();
    let lod_vertex_count = |renderer: &ViewportRenderer| {
        renderer
            .world_entities
            .iter()
            .find_map(|entity| {
                renderer
                    .app
                    .world
                    .get_component::<MeshFilter3D>(*entity)
                    .and_then(|filter| {
                        filter
                            .lod_meshes
                            .first()
                            .and_then(Handle::get)
                            .map(|mesh| mesh.vertex_count())
                    })
            })
            .unwrap()
    };
    assert_eq!(lod_vertex_count(&renderer), first_lod.vertex_count());

    record_import_output(
        dir.path(),
        mesh_id,
        &encode_mesh(&second).unwrap(),
        "acacia.mesh.mesh",
    );
    renderer.refresh_imported_assets(&[mesh_id], &[]).unwrap();
    assert_eq!(lod_vertex_count(&renderer), second_lod.vertex_count());

    renderer.app.world.swap_events();
    let events = renderer.app.world.read_events::<AssetEvent>().unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == lod_id))
    );
}

/// A scaffold-style untextured unlit material, the shape `default.acaciadata`
/// carries.
pub(super) const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlitmaterial\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

pub(super) fn material_artifact(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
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
            name: "Cube".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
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
fn set_world_hydrates_materials_from_the_project_import_store() {
    // A compiled material in the project import store must reach the
    // `MaterialStore` without any built runtime catalog.
    let dir = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    let material_bytes = material_artifact(DEFAULT_UNLIT_ACACIADATA);
    record_import_output(dir.path(), material_id, &material_bytes, "Material");

    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
    renderer.set_world(&world).unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore");
    assert!(
        store.contains(MaterialId(material_id)),
        "material should hydrate from the project import store"
    );
    let material = store
        .get::<UnlitMaterial>(MaterialId(material_id))
        .expect("default.acaciadata routes to the unlit draw list");
    assert_eq!(material.base_color, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn action_digest_refresh_replaces_a_loaded_material_with_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    record_import_output(
        dir.path(),
        material_id,
        &material_artifact(
            "type = \"acacia.material.unlitmaterial\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n",
        ),
        "Material",
    );

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
    renderer
        .set_world(&world_with_material_renderer(material_id))
        .unwrap();
    let grid_material = renderer
        .app
        .world
        .get_component::<MeshRenderer3D>(renderer.grid_entity)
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

    record_import_output(
        dir.path(),
        material_id,
        &material_artifact(
            "type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n",
        ),
        "Material",
    );
    let refreshed = renderer
        .refresh_imported_assets(&[material_id], &[])
        .unwrap();

    assert_eq!(refreshed.materials, 1);
    assert_eq!(color(&renderer), [1.0, 0.0, 0.0, 1.0]);
    assert!(
        renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .unwrap()
            .contains(grid_material)
    );
}

#[test]
fn corrupt_changed_texture_drops_the_previously_loaded_image() {
    let dir = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material = material_artifact(&format!(
        "type = \"acacia.material.pbrmaterial\"\nbase_color = [1.0, 1.0, 1.0, 1.0]\nalbedo_texture = \"{texture_id}\"\n"
    ));
    record_import_output(dir.path(), material_id, &material, "Material");
    record_import_output(
        dir.path(),
        texture_id,
        &texture_artifact_1x1([20, 40, 60, 255]),
        "acacia.image.texture",
    );

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
    renderer
        .set_world(&world_with_material_renderer(material_id))
        .unwrap();
    let texture_loaded = |renderer: &ViewportRenderer| {
        let store = renderer.app.world.get_resource::<MaterialStore>().unwrap();
        let material = store.material(MaterialId(material_id)).unwrap();
        let acacia_material::material::MaterialTextureSources::Pbr(textures) =
            material.texture_sources()
        else {
            return false;
        };
        textures
            .base
            .asset
            .is_some_and(|handle| handle.get().is_some())
    };
    assert!(texture_loaded(&renderer));

    record_import_output(
        dir.path(),
        texture_id,
        b"not an image",
        "acacia.image.texture",
    );
    renderer
        .refresh_imported_assets(&[texture_id], &[])
        .unwrap();

    assert!(
        !texture_loaded(&renderer),
        "a failed dependency refresh must not retain the old loaded texture"
    );
}

#[test]
fn action_digest_refresh_evicts_an_unreferenced_material_before_a_future_reload() {
    let dir = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    record_import_output(
        dir.path(),
        material_id,
        &material_artifact(
            "type = \"acacia.material.unlitmaterial\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n",
        ),
        "Material",
    );
    let material_world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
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

    record_import_output(
        dir.path(),
        material_id,
        &material_artifact(
            "type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n",
        ),
        "Material",
    );
    renderer
        .refresh_imported_assets(&[material_id], &[])
        .unwrap();
    assert!(
        !renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .unwrap()
            .contains(MaterialId(material_id))
    );

    renderer.reload_world(&material_world).unwrap();
    let store = renderer.app.world.get_resource::<MaterialStore>().unwrap();
    let material = store.get::<UnlitMaterial>(MaterialId(material_id)).unwrap();
    assert_eq!(material.base_color, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn exact_import_output_wins_over_the_acaciadata_source() {
    let project = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    let material_rel = "assets/materials/default.acaciadata";
    let material_abs = project.path().join(material_rel);
    std::fs::create_dir_all(material_abs.parent().unwrap()).unwrap();
    std::fs::write(
        &material_abs,
        "type = \"acacia.material.unlitmaterial\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n",
    )
    .unwrap();

    let registry = format!(
        "schema = 1\n\n[[assets]]\nid = \"{material_id}\"\npath = \"{material_rel}\"\nkey = \"project://{material_rel}\"\ntype_name = \"Material\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
    );
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&registry).unwrap();
    write.commit().unwrap();
    record_import_output(
        project.path(),
        material_id,
        &material_artifact(
            "type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n",
        ),
        "Material",
    );

    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, project.path());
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
