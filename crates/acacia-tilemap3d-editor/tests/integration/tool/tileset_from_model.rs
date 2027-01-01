use super::creation::{asset_files, node_ids};
use super::*;
use acacia_core::Entity;
use acacia_ecs::{World, WorldTransform3D};
use acacia_editor_host::model_meshes::{ModelMesh, ModelMeshReader};
use acacia_render3d::{MeshFilter, MeshRenderer};
use acacia_tilemap3d::{StoredTileCollisionKind3D, StoredTileset3D};
use glam::{Affine3A, Vec3};

const CREATE: &str = "menu:Assets/Create Tileset 3D From Model";

/// A double of the 3D renderer's model mesh reader: the editor app links the
/// real one from that package's editor, which the host does not depend on.
/// It reads the components the real one reads.
const MODEL_MESHES: ModelMeshReader = ModelMeshReader {
    package: "acacia-rendering3d",
    read: read_model_mesh,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(MODEL_MESHES);
}

fn read_model_mesh(world: &World, entity: Entity) -> Result<Option<ModelMesh>, &'static str> {
    let Some(filter) = world.get::<MeshFilter>(entity) else {
        return Ok(None);
    };
    let renderer = world.get::<MeshRenderer>(entity).ok_or("has no material renderer")?;
    let transform = world.get::<WorldTransform3D>(entity).ok_or("has no 3D transform")?;
    Ok(Some(ModelMesh {
        mesh: acacia_render3d::engine::mesh_filter_handle(&filter).id(),
        material: renderer.material().id(),
        transform: *transform,
        shadow_casting_mode: renderer.shadow_casting_mode(),
    }))
}

fn import_nested_model(tools: &TileTools) -> String {
    let mut session = tools.services.session().borrow_mut();
    assert!(session.refresh_assets().is_success());
    dispatch(
        &mut session,
        "Acacia.Project.EnginePackages.SetEnabled",
        json!({"enabled": ["acacia-tilemap3d", "acacia-ui", "acacia-import-gltf"]}),
    );
    assert!(session.refresh_assets().is_success());
    let mut bytes = Vec::new();
    for point in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        for value in point {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    for index in [0u16, 1, 2, 0, 3, 1, 0, 2, 3, 1, 3, 2] {
        bytes.extend_from_slice(&index.to_le_bytes());
    }
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let primitive = |material| json!({"attributes": {"POSITION": 0}, "indices": 1, "material": material});
    let model = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [
            {"name": "Parent", "children": [1,2], "translation": [10,2,-3], "rotation": [0,half,0,half], "scale": [2,2,2]},
            {"name": "Arch", "mesh": 0, "translation": [1,0,2], "rotation": [half,0,0,half], "scale": [1,3,4]},
            {"name": "Group", "children": [3], "translation": [-1,0,1]},
            {"name": "Column", "mesh": 1, "translation": [0,3,0], "scale": [1,2,1]}],
        "meshes": [{"name": "ArchMesh", "primitives": [primitive(0)]}, {"name": "ColumnMesh", "primitives": [primitive(1)]}],
        "materials": [{"name": "Stone", "pbrMetallicRoughness": {"baseColorFactor": [1,0,0,1]}}, {"name": "Metal", "pbrMetallicRoughness": {"baseColorFactor": [0,1,0,1]}}],
        "buffers": [{"byteLength": bytes.len(), "uri": format!("data:application/octet-stream;base64,{}", BASE64.encode(&bytes))}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 48}, {"buffer": 0, "byteOffset": 48, "byteLength": 24}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [0,0,0], "max": [1,1,1]}, {"bufferView": 1, "componentType": 5123, "count": 12, "type": "SCALAR"}]
    });
    let response = dispatch(
        &mut session,
        "Acacia.Editor.Session.Assets.WriteBytes",
        json!({
            "path": "assets/nested.gltf", "bytes": BASE64.encode(serde_json::to_vec(&model).unwrap()), "undoLabel": "Import nested model"
        }),
    );
    let id = response.value.unwrap().as_str().unwrap().to_owned();
    let snapshot = session.snapshot();
    assert!(
        snapshot
            .assets
            .iter()
            .any(|asset| asset.path == "assets/nested.gltf#node.acacia"),
        "actual model node output is required: {:?}",
        snapshot.assets
    );
    assert_eq!(
        snapshot
            .assets
            .iter()
            .filter(
                |asset| (asset.path == "assets/nested.gltf" || asset.path.starts_with("assets/nested.gltf#"))
                    && asset.kind == "acacia.mesh.mesh"
            )
            .count(),
        2,
        "the model owns its primary mesh output and the second mesh fragment"
    );
    assert!(session.select_asset(&id).is_success());
    dispatch(&mut session, "Acacia.Editor.Session.Undo.Clear", json!({}));
    id
}

fn created(tools: &TileTools, path: &str) -> (String, StoredTileset3D) {
    let file = tools.project.join(path);
    let source = std::fs::read_to_string(&file).expect("created tileset source");
    let stored: StoredTileset3D = toml::from_str(&source).unwrap();
    let snapshot = tools.services.session().borrow().snapshot();
    let asset = snapshot.assets.iter().find(|asset| asset.path == path).unwrap();
    assert_eq!(asset.kind, "acacia.tilemap.tileset3d");
    (asset.id.clone(), stored)
}

fn assert_parts(tools: &TileTools, stored: &StoredTileset3D, collision: StoredTileCollisionKind3D) {
    assert_eq!(stored.type_name.as_deref(), Some("acacia.tilemap.tileset3d"));
    assert_eq!(
        stored.tiles.len(),
        2,
        "one tile per mesh node, excluding non-mesh parents"
    );
    let snapshot = tools.services.session().borrow().snapshot();
    let mut materials = std::collections::HashSet::new();
    for (index, tile) in stored.tiles.iter().enumerate() {
        assert_eq!(tile.id, index as u32);
        assert_eq!(tile.collision, collision);
        assert!(tile.collision_box.is_none());
        assert!(
            tile.collision_mesh.is_none(),
            "mesh collision must retain the part transform"
        );
        assert_eq!(tile.shadow_casting_mode, acacia_core::ShadowCastingMode::On);
        assert_eq!(tile.parts.len(), 1);
        let part = &tile.parts[0];
        let (mesh_path, material_path) = match tile.name.as_str() {
            "Arch" => ("assets/nested.gltf", "assets/nested.gltf#material/0.acaciadata"),
            "Column" => (
                "assets/nested.gltf#mesh/1.acaciadata",
                "assets/nested.gltf#material/1.acaciadata",
            ),
            name => panic!("model mesh node name was not preserved: {name}"),
        };
        let original_mesh = snapshot.assets.iter().find(|asset| asset.path == mesh_path).unwrap();
        let original_material = snapshot
            .assets
            .iter()
            .find(|asset| asset.path == material_path)
            .unwrap();
        assert_eq!(original_mesh.kind, "acacia.mesh.mesh");
        assert_eq!(original_material.kind, "acacia.material.pbrmaterial");
        assert_eq!(part.mesh.to_string(), original_mesh.id, "{} mesh", tile.name);
        assert_eq!(
            part.material.to_string(),
            original_material.id,
            "{} material",
            tile.name
        );
        materials.insert(part.material);
        let (translation, rotation, scale) = match tile.name.as_str() {
            "Arch" => (
                Vec3::new(14.0, 2.0, -5.0),
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::new(2.0, 6.0, 8.0),
            ),
            "Column" => (
                Vec3::new(12.0, 8.0, -1.0),
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                Vec3::new(2.0, 4.0, 2.0),
            ),
            name => panic!("model mesh node name was not preserved: {name}"),
        };
        let actual = Affine3A::from_scale_rotation_translation(
            Vec3::from_array(part.scale),
            Quat::from_array(part.rotation),
            Vec3::from_array(part.translation),
        );
        let expected = Affine3A::from_scale_rotation_translation(scale, rotation, translation);
        assert!(
            actual.abs_diff_eq(expected, 0.0001),
            "{}: {actual:?} != {expected:?}",
            tile.name
        );
    }
    assert_eq!(materials.len(), 2, "preserve each imported material");
}

#[test]
fn model_menu_preserves_nested_mesh_nodes_and_journals_one_undo_redo() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    import_nested_model(&tools);
    let nodes = node_ids(&tools);
    let files = asset_files(&tools.project.join("assets"));
    tools.services.execute_extension_command(CREATE).unwrap();
    let (id, stored) = created(&tools, "assets/nested-tileset3d.acaciadata");
    assert_parts(&tools, &stored, StoredTileCollisionKind3D::Box);
    assert_eq!(node_ids(&tools), nodes);
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(asset_files(&tools.project.join("assets")), files);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    tools.history("Acacia.Editor.Session.Undo.Redo");
    assert_eq!(created(&tools, "assets/nested-tileset3d.acaciadata"), (id, stored));
}

#[test]
fn model_menu_collision_choices_keep_transformed_parts() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    import_nested_model(&tools);
    for (suffix, kind) in [
        (" (Mesh Collision)", StoredTileCollisionKind3D::Mesh),
        (" (No Collision)", StoredTileCollisionKind3D::None),
    ] {
        tools
            .services
            .execute_extension_command(&format!("{CREATE}{suffix}"))
            .unwrap();
        let (_, stored) = created(&tools, "assets/nested-tileset3d.acaciadata");
        assert_parts(&tools, &stored, kind);
        tools.history("Acacia.Editor.Session.Undo.Undo");
        assert!(!tools.services.session().borrow().snapshot().can_undo);
    }
}

#[test]
fn model_menu_preserves_occupied_unimported_destinations() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    import_nested_model(&tools);
    let file = tools.project.join("assets/nested-tileset3d.acaciadata");
    let directory = tools.project.join("assets/nested-tileset3d-1.acaciadata");
    std::fs::write(&file, b"unimported source bytes").unwrap();
    std::fs::create_dir(&directory).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        "missing-target",
        tools.project.join("assets/nested-tileset3d-2.acaciadata"),
    )
    .unwrap();
    let before = asset_files(&tools.project.join("assets"));
    tools.services.execute_extension_command(CREATE).unwrap();
    let suffix = if cfg!(unix) { 3 } else { 2 };
    let (_, stored) = created(&tools, &format!("assets/nested-tileset3d-{suffix}.acaciadata"));
    assert_parts(&tools, &stored, StoredTileCollisionKind3D::Box);
    assert_eq!(std::fs::read(&file).unwrap(), b"unimported source bytes");
    assert!(directory.is_dir());
    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(asset_files(&tools.project.join("assets")), before);
    assert!(!tools.services.session().borrow().snapshot().can_undo);
}

#[test]
fn model_menu_refuses_missing_selection_and_bare_mesh_without_residue() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let nodes = node_ids(&tools);
    let files = asset_files(&tools.project.join("assets"));
    let check = |reason: &str| {
        assert!(matches!(
            tools.services.execute_extension_command(CREATE),
            Err(acacia_editor_host::editor_services::ExtensionServiceError::CommandDisabled { .. })
        ));
        let refused = EditorHost::new().dispatch(
            &mut tools.services.session().borrow_mut(),
            request(
                acacia_tilemap3d_editor::routes::api::EDITOR_SESSION_TILESET3D_FROM_SELECTED_MODEL,
                json!({"collision": "box"}),
            ),
        );
        assert!(!refused.is_success(), "{refused:?}");
        assert!(format!("{refused:?}").contains(reason), "{refused:?}");
        assert_eq!(node_ids(&tools), nodes);
        assert_eq!(asset_files(&tools.project.join("assets")), files);
        assert!(!tools.services.session().borrow().snapshot().can_undo);
        assert_eq!(tools.services.session().borrow().operation_scope_depth(), 0);
    };
    check("Select an imported model asset first");
    let id = tools
        .services
        .session()
        .borrow()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/cube.mesh")
        .unwrap()
        .id
        .clone();
    assert!(tools.services.session().borrow_mut().select_asset(&id).is_success());
    tools.history("Acacia.Editor.Session.Undo.Clear");
    assert!(!tools.services.session().borrow().snapshot().can_undo);
    check("Select an imported model with a node output");
}
