use super::*;

#[test]
fn set_world_loads_real_meshes_from_the_import_cache() {
    // End-to-end: a world node referencing a mesh asset whose ACM bytes sit in
    // the import cache must hydrate the real geometry.
    let dir = tempfile::tempdir().unwrap();
    let mesh_id = AssetId::new();
    let sphere = sphere_mesh(32, 16);
    let expected = sphere.positions.len();
    std::fs::write(
        dir.path().join(format!("{mesh_id}.bin")),
        encode_mesh(&sphere),
    )
    .unwrap();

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
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
    let mesh_id = AssetId::new();
    let first = cube_mesh();
    let second = sphere_mesh(32, 16);
    std::fs::write(
        dir.path().join(format!("{mesh_id}.bin")),
        encode_mesh(&first),
    )
    .unwrap();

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
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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

    std::fs::write(
        dir.path().join(format!("{mesh_id}.bin")),
        encode_mesh(&second),
    )
    .unwrap();
    let refreshed = renderer.refresh_imported_assets(&[mesh_id], &[]);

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
    let mesh_path = dir.path().join(format!("{mesh_id}.bin"));
    std::fs::write(&mesh_path, encode_mesh(&first)).unwrap();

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
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
    renderer.refresh_imported_assets(&[mesh_id], &[]);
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

fn png_1x1(pixel: [u8; 4]) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(1, 1, image::Rgba(pixel)))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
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
    let material_id = AssetId::new();
    std::fs::write(
        dir.path().join(format!("{material_id}.bin")),
        DEFAULT_UNLIT_ACACIADATA,
    )
    .unwrap();

    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
    let material_id = AssetId::new();
    let material_path = dir.path().join(format!("{material_id}.bin"));
    std::fs::write(
        &material_path,
        "type = \"acacia.material.unlit\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n",
    )
    .unwrap();

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
        "type = \"acacia.material.unlit\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n",
    )
    .unwrap();
    let refreshed = renderer.refresh_imported_assets(&[material_id], &[]);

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
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    std::fs::write(
        dir.path().join(format!("{material_id}.bin")),
        format!(
            "type = \"acacia.material.pbr\"\nbase_color = [1.0, 1.0, 1.0, 1.0]\nalbedo_texture = \"{texture_id}\"\n"
        ),
    )
    .unwrap();
    let texture_path = dir.path().join(format!("{texture_id}.tex"));
    std::fs::write(&texture_path, png_1x1([20, 40, 60, 255])).unwrap();

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
    renderer.refresh_imported_assets(&[texture_id], &[]);

    assert!(
        !texture_loaded(&renderer),
        "a failed dependency refresh must not retain the old loaded texture"
    );
}

#[test]
fn fingerprint_refresh_evicts_an_unreferenced_material_before_a_future_reload() {
    let dir = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    let material_path = dir.path().join(format!("{material_id}.bin"));
    std::fs::write(
        &material_path,
        "type = \"acacia.material.unlit\"\nbase_color = [0.0, 0.0, 1.0, 1.0]\n",
    )
    .unwrap();
    let material_world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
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
        "type = \"acacia.material.unlit\"\nbase_color = [1.0, 0.0, 0.0, 1.0]\n",
    )
    .unwrap();
    renderer.refresh_imported_assets(&[material_id], &[]);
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
fn set_world_hydrates_materials_from_the_registry_when_absent_from_cache() {
    // With the material missing from the import cache, the project's
    // `assets.registry` source path must still resolve the bytes.
    let project = tempfile::tempdir().unwrap();
    let cache = project.path().join(".acacia-cache/imports/desktop");
    std::fs::create_dir_all(&cache).unwrap();

    let material_id = AssetId::new();
    let material_rel = "assets/materials/default.acaciadata";
    let material_abs = project.path().join(material_rel);
    std::fs::create_dir_all(material_abs.parent().unwrap()).unwrap();
    std::fs::write(&material_abs, DEFAULT_UNLIT_ACACIADATA).unwrap();

    let registry = format!(
        "schema = 1\n\n[[assets]]\nid = \"{material_id}\"\npath = \"{material_rel}\"\nkey = \"project://{material_rel}\"\ntype_name = \"Material\"\n"
    );
    std::fs::write(project.path().join("assets.registry"), registry).unwrap();

    // The cache directory is empty, so resolution must fall through to the
    // registry source path.
    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(cache);
    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_world(&world).unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore");
    assert!(
        store.contains(MaterialId(material_id)),
        "material should hydrate from the registry source path"
    );
    assert!(store
        .get::<UnlitMaterial>(MaterialId(material_id))
        .is_some());
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn registry_html_source_resolves_canonical_project_paths() {
    let project = tempfile::tempdir().unwrap();
    let document_id = AssetId::new();
    let document_rel = "assets/ui/hud.html";
    let document_abs = project.path().join(document_rel);
    std::fs::create_dir_all(document_abs.parent().unwrap()).unwrap();
    std::fs::write(&document_abs, b"<html><body>source html</body></html>").unwrap();

    let registry = format!(
        "schema = 1\n\n[[assets]]\nid = \"{document_id}\"\npath = \"{document_rel}\"\nkey = \"project://{document_rel}\"\ntype_name = \"UIDocument\"\n"
    );
    std::fs::write(project.path().join("assets.registry"), registry).unwrap();

    let bytes = read_html_source_from_registry(project.path(), document_id)
        .expect("canonical project-relative UIDocument source should resolve");
    assert_eq!(bytes, b"<html><body>source html</body></html>");
}
