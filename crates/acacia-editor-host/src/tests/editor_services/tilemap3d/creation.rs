use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const CREATE: &str = "menu:Create/3D/Tilemap 3D";

pub(super) fn node_ids(tools: &TileTools) -> BTreeSet<String> {
    tools
        .services
        .session()
        .borrow()
        .snapshot()
        .nodes
        .into_iter()
        .map(|node| node.id)
        .collect()
}

pub(super) fn asset_files(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
        {
            files.insert(
                path.clone(),
                std::fs::read_link(&path)
                    .unwrap()
                    .to_string_lossy()
                    .as_bytes()
                    .to_vec(),
            );
        } else if path.is_dir() {
            files.extend(asset_files(&path));
        } else {
            files.insert(path.clone(), std::fs::read(path).unwrap());
        }
    }
    files
}

fn created(tools: &TileTools, before: &BTreeSet<String>) -> (String, String, PathBuf) {
    let snapshot = tools.services.session().borrow().snapshot();
    let nodes: Vec<_> = snapshot
        .nodes
        .iter()
        .filter(|node| !before.contains(&node.id))
        .collect();
    assert_eq!(nodes.len(), 1);
    let node = nodes[0];
    assert_eq!(node.dimension, NodeDimension::D3);
    assert!(
        node.parent_id.is_none(),
        "creation is top-level, independent of selection"
    );
    let id = node.components["Tilemap3D"].as_table().unwrap()["TileData"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(id, AssetId::NIL.to_string());
    let asset = snapshot.assets.iter().find(|asset| asset.id == id).unwrap();
    assert_eq!(asset.kind, "acacia.tilemap.tiledata3d");
    let file = tools.project.join(&asset.path);
    let data = TileData3D::from_source(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(data.used_cell_count(), 0);
    assert!(data.cell_bounds().is_empty());
    let active = dispatch(
        &mut tools.services.session().borrow_mut(),
        "Acacia.Editor.World.Selection.Active",
        json!({}),
    );
    assert_eq!(active.value.unwrap().as_str(), Some(node.id.as_str()));
    (node.id.clone(), id, file)
}

fn assert_no_mutation(
    tools: &TileTools,
    nodes: &BTreeSet<String>,
    files: &BTreeMap<PathBuf, Vec<u8>>,
) {
    assert_eq!(&node_ids(tools), nodes);
    assert_eq!(&asset_files(&tools.project.join("assets")), files);
    let session = tools.services.session().borrow();
    assert!(!session.snapshot().can_undo);
    assert_eq!(session.operation_scope_depth(), 0);
}

#[test]
fn create_tilemap3d_makes_node_and_empty_asset_in_one_undo_redo_step() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    tools.services.execute_extension_command(CREATE).unwrap();
    let (node, id, file) = created(&tools, &before_nodes);
    assert_eq!(node_ids(&tools).len(), before_nodes.len() + 1);
    assert!(file.starts_with(tools.project.join("assets")));
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_no_mutation(&tools, &before_nodes, &before_files);
    assert!(!file.exists());
    assert!(
        !tools
            .services
            .session()
            .borrow()
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.id == id)
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Redo");
    let restored = created(&tools, &before_nodes);
    assert_eq!(restored, (node, id, file));
}

#[test]
fn create_tilemap3d_chooses_a_unique_asset_without_overwriting_existing_data() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let mut seed = TileData3D::new();
    seed.set_tile(
        IVec3::ZERO,
        acacia_tilemap::tilemap3d::TileCell3D::new(7, CellOrientation::IDENTITY),
    )
    .unwrap();
    let seed_bytes = seed.to_source().unwrap().into_bytes();
    let existing = dispatch(&mut tools.services.session().borrow_mut(), "Acacia.Editor.Assets.EditorAssets.WriteBytes", json!({
        "path": "assets/Tilemap-3D.acaciadata", "bytes": BASE64.encode(&seed_bytes), "undoLabel": "Seed existing data"
    })).value.unwrap().as_str().unwrap().to_owned();
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    tools.services.execute_extension_command(CREATE).unwrap();
    let (_, id, file) = created(&tools, &before_nodes);
    assert_ne!(id, existing);
    assert_eq!(file, tools.project.join("assets/Tilemap-3D-1.acaciadata"));
    assert_eq!(
        std::fs::read(tools.project.join("assets/Tilemap-3D.acaciadata")).unwrap(),
        seed_bytes
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_no_mutation(&tools, &before_nodes, &before_files);
}

#[test]
fn create_tilemap3d_refuses_an_unsaved_world_before_any_node_or_file_mutation() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    assert!(
        tools
            .services
            .session()
            .borrow_mut()
            .new_world(None)
            .is_success()
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    let error = tools
        .services
        .execute_extension_command(CREATE)
        .unwrap_err();
    assert!(
        error.contains("Save the world"),
        "user-visible saved-world precondition: {error}"
    );
    assert_no_mutation(&tools, &before_nodes, &before_files);
}

#[test]
fn create_tilemap3d_preserves_unimported_file_directory_and_symlink_destinations() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let file = tools.project.join("assets/Tilemap-3D.acaciadata");
    let directory = tools.project.join("assets/Tilemap-3D-1.acaciadata");
    std::fs::write(&file, b"unimported source bytes").unwrap();
    std::fs::create_dir(&directory).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        "missing-unimported-target",
        tools.project.join("assets/Tilemap-3D-2.acaciadata"),
    )
    .unwrap();
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    tools.services.execute_extension_command(CREATE).unwrap();
    let (_, _, created) = created(&tools, &before_nodes);
    let suffix = if cfg!(unix) { 3 } else { 2 };
    assert_eq!(
        created,
        tools
            .project
            .join(format!("assets/Tilemap-3D-{suffix}.acaciadata"))
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"unimported source bytes");
    assert!(directory.is_dir());
    #[cfg(unix)]
    assert_eq!(
        std::fs::read_link(tools.project.join("assets/Tilemap-3D-2.acaciadata")).unwrap(),
        PathBuf::from("missing-unimported-target")
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Undo");
    assert_no_mutation(&tools, &before_nodes, &before_files);
    assert!(directory.is_dir());
}

#[test]
fn create_tilemap3d_refuses_an_unsaved_world_hint_colliding_with_a_saved_document() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let saved = std::fs::read(tools.project.join("assets/tiles.acacia")).unwrap();
    assert!(
        tools
            .services
            .session()
            .borrow_mut()
            .new_world(Some("assets/tiles.acacia".into()))
            .is_success()
    );
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    let error = tools
        .services
        .execute_extension_command(CREATE)
        .unwrap_err();
    assert!(
        error.contains("Save the world"),
        "persisted identity preflight: {error}"
    );
    assert_eq!(
        std::fs::read(tools.project.join("assets/tiles.acacia")).unwrap(),
        saved
    );
    assert_no_mutation(&tools, &before_nodes, &before_files);
}

#[test]
fn create_tilemap3d_package_preflight_fence_failure_leaves_no_node_asset_or_undo_residue() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    let fence = acacia_asset::ProjectImportStore::acquire_write_fence(&tools.project).unwrap();
    let error = tools
        .services
        .execute_extension_command(CREATE)
        .unwrap_err();
    assert!(
        error.contains("Failed to recover interrupted package refresh")
            && error.contains("active project fence"),
        "actual package-preflight fence failure: {error}"
    );
    drop(fence);
    assert_no_mutation(&tools, &before_nodes, &before_files);
}

#[test]
fn create_tilemap3d_is_not_declared_without_the_package() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::without_tilemap();
    let state = serde_json::to_value(
        dispatch(
            &mut tools.services.session().borrow_mut(),
            "Acacia.Editor.Packages.EnginePackages.GetPackages",
            json!({}),
        )
        .value
        .unwrap(),
    )
    .unwrap();
    assert!(
        !state["enabled"]
            .as_array()
            .unwrap()
            .iter()
            .any(|package| package == "acacia-tilemap3d")
    );
    {
        let declarations = tools.services.managed_editor().borrow();
        assert!(!declarations.tools.iter().any(|tool| tool.id == TOOL));
        assert!(
            !declarations
                .overlays
                .iter()
                .any(|overlay| overlay.id == "acacia.tilemap3d.palette")
        );
        assert!(
            !declarations
                .node_creations
                .iter()
                .any(|creation| creation.menu_path == "Create/3D/Tilemap 3D")
        );
    }
    tools.history("Acacia.Editor.Undo.EditorUndo.Clear");
    let before_nodes = node_ids(&tools);
    let before_files = asset_files(&tools.project.join("assets"));
    let error = tools
        .services
        .execute_extension_command(CREATE)
        .unwrap_err();
    assert!(
        error.contains("is not registered in this session"),
        "undeclared command: {error}"
    );
    assert_no_mutation(&tools, &before_nodes, &before_files);
}
