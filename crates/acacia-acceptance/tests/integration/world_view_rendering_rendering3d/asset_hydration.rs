use acacia_core::AssetId;
use acacia_ecs::IncludeInactive;
use acacia_editor_test_support::world_view::node_3d;
use acacia_editor_test_support::world_view::test_world;
use acacia_loader::AssetEvent;
use acacia_loader::Handle;
use acacia_material::MaterialStore;
use acacia_material::UnlitMaterial;
use acacia_mesh::LodLevel;
use acacia_mesh::cube_mesh;
use acacia_mesh::encode_mesh;
use acacia_mesh::plane_mesh;
use acacia_mesh::sphere_mesh;
use acacia_node::NodeData;
use acacia_node::NodeFile;
use acacia_node::NodeHeader;
use acacia_render3d::components::MaterialId;
use acacia_render3d::components::MeshFilter3D;
use acacia_render3d::components::MeshRenderer3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::asset_hydration::DEFAULT_UNLIT_ACACIADATA;
use acacia_rendering_editor::viewport::test_support::asset_hydration::configure_import_store;
use acacia_rendering_editor::viewport::test_support::asset_hydration::material_artifact;
use acacia_rendering_editor::viewport::test_support::asset_hydration::record_import_output;
use acacia_rendering_editor::viewport::test_support::asset_hydration::texture_artifact_1x1;
use acacia_rendering_editor::viewport::test_support::asset_hydration::world_with_material_renderer;
use uuid::Uuid;

use super::overlays;

#[test]
fn set_world_loads_real_meshes_from_the_project_import_store() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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

#[test]
fn set_world_hydrates_materials_from_the_project_import_store() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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
        .get_component::<MeshRenderer3D>(overlays(&renderer).grid)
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
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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
