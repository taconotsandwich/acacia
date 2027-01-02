//! Editor Create workflow: 4 x 4 x 64 m flat terrain in one undo step with
//! ID-preserving undo/redo, plus rename/delete reference warnings and
//! post-rename loading by UUID.

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{AssetId, AssetState, Vector3};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_editor::session::{AssetCreation, EditorCommandStatus};
use acacia_editor::state::ConsoleLevel;
use acacia_loader::development::mount_project_imports;
use acacia_loader::{AssetLoaderPlugin, AssetServer};
use acacia_terrain::{
    StreamingConfig, Terrain3D, TerrainData, TerrainPlugin3D, TerrainStreamingSource, TerrainSurface, TerrainTile,
};
use acacia_terrain3d_editor::create::exact_default_flat_height;
use glam::Vec3;

fn expected_terrain_files(stem: &str) -> Vec<String> {
    let mut paths = Vec::with_capacity(17);
    for y in 0..4u32 {
        for x in 0..4u32 {
            paths.push(format!("assets/terrains/{stem}/{stem}-x{x}-y{y}.terrain-tile"));
        }
    }
    paths.push(format!("assets/terrains/{stem}.acaciadata"));
    paths
}

fn asset_ids_by_path(session: &acacia_editor::session::EditorSession, paths: &[String]) -> BTreeMap<String, AssetId> {
    let mut map = BTreeMap::new();
    for path in paths {
        if let Some(entry) = session.assets().iter().find(|entry| entry.path == *path) {
            let id: AssetId = entry.id.parse().expect("valid asset UUID");
            map.insert(path.clone(), id);
        }
    }
    map
}

#[test]
fn create_terrain3d_makes_4x4_tiles_and_undo_redo_preserves_all_asset_ids() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("terrain-create");
    let mut session = crate::open_terrain3d_session(&project_dir);

    let result = session.create_and_select_asset(AssetCreation::Template {
        kind: "terrain3d",
        template: "",
    });
    assert_eq!(result.status, EditorCommandStatus::Succeeded, "{}", result.message);

    let expected_paths = expected_terrain_files("Terrain3D");
    for rel in &expected_paths {
        assert!(project_dir.join(rel).is_file(), "missing created file {rel}");
    }
    let created_ids = asset_ids_by_path(&session, &expected_paths);
    assert_eq!(created_ids.len(), 17, "expected 16 tiles + 1 terrain asset");
    let unique_count: std::collections::HashSet<AssetId> = created_ids.values().copied().collect();
    assert_eq!(unique_count.len(), 17, "all 17 created asset IDs must be distinct");

    // Undo once: all 17 files and their registry entries must disappear.
    let undo_result = session.undo();
    assert_eq!(
        undo_result.status,
        EditorCommandStatus::Succeeded,
        "{}",
        undo_result.message
    );
    for rel in &expected_paths {
        assert!(!project_dir.join(rel).exists(), "undo must remove created file {rel}");
    }
    assert!(
        asset_ids_by_path(&session, &expected_paths).is_empty(),
        "undo must remove all 17 assets from editor registry"
    );

    // Redo once: all 17 files must return with the exact same AssetIds.
    let redo_result = session.redo();
    assert_eq!(
        redo_result.status,
        EditorCommandStatus::Succeeded,
        "{}",
        redo_result.message
    );
    for rel in &expected_paths {
        assert!(project_dir.join(rel).is_file(), "redo must restore created file {rel}");
    }
    let restored_ids = asset_ids_by_path(&session, &expected_paths);
    assert_eq!(
        restored_ids, created_ids,
        "redo must restore every tile and terrain asset with its exact original AssetId"
    );
}

#[test]
fn renaming_or_deleting_referenced_tile_warns_and_renamed_tile_still_loads() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("terrain-rename");
    let mut session = crate::open_terrain3d_session(&project_dir);

    let create_res = session.create_and_select_asset(AssetCreation::Template {
        kind: "terrain3d",
        template: "",
    });
    assert_eq!(
        create_res.status,
        EditorCommandStatus::Succeeded,
        "{}",
        create_res.message
    );

    let tile_0_0_path = "assets/terrains/Terrain3D/Terrain3D-x0-y0.terrain-tile";
    let terrain_path = "assets/terrains/Terrain3D.acaciadata";
    let tile_0_0_id_str = session
        .assets()
        .iter()
        .find(|entry| entry.path == tile_0_0_path)
        .expect("tile (0, 0) asset")
        .id
        .clone();
    let terrain_id: AssetId = session
        .assets()
        .iter()
        .find(|entry| entry.path == terrain_path)
        .expect("terrain asset")
        .id
        .parse()
        .expect("terrain UUID");

    let before_rename_count = session.snapshot().console_entries.len();
    let rename_res = session.rename_asset(&tile_0_0_id_str, "meadow_origin.terrain-tile");
    assert_eq!(
        rename_res.status,
        EditorCommandStatus::Succeeded,
        "{}",
        rename_res.message
    );

    let rename_warns: Vec<String> = session.snapshot().console_entries[before_rename_count..]
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Warn)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(
        rename_warns.iter().any(|msg| msg.contains(terrain_path)),
        "renaming a referenced terrain tile must warn naming {terrain_path}, got: {rename_warns:?}"
    );
    assert!(
        project_dir
            .join("assets/terrains/Terrain3D/meadow_origin.terrain-tile")
            .is_file(),
        "renamed tile file must exist on disk"
    );

    // Mount the live import store and verify the terrain still finds and loads
    // the renamed tile (0, 0) by its UUID.
    let store = Arc::new(ProjectImportStore::open(&project_dir).expect("open import store"));
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        mount_project_imports(&mut server, store, ImportTarget::default()).expect("mount project imports");
    }
    let terrain_handle = app.world.resource::<AssetServer>().load::<TerrainData>(terrain_id);
    let terrain_entity = app.world.spawn();
    app.world.add_component(
        terrain_entity,
        Terrain3D::default()
            .with_terrain_data_handle(terrain_handle.clone())
            .with_streaming_config(
                StreamingConfig::default()
                    .with_load_distance(128.0)
                    .with_hysteresis_margin(16.0)
                    .with_memory_budget_mb(64)
                    .with_max_concurrent_loads(16)
                    .with_mip_streaming(true),
            )
            .unwrap(),
    );
    let source = app.world.spawn();
    app.world.add_component(source, TerrainStreamingSource {});
    app.world.add_component(
        source,
        Transform3D::identity()
            .with_local_position(Vector3::new(2.0, 0.0, 1.0))
            .to_world(),
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut sampled = None;
    while Instant::now() < deadline {
        app.run_once();
        if terrain_handle.state() == AssetState::Loaded {
            let terrain = app.world.get_component::<Terrain3D>(terrain_entity).unwrap();
            let tiles: Vec<TerrainTile> = app
                .world
                .get_component::<Children>(terrain_entity)
                .map(|children| {
                    children
                        .0
                        .iter()
                        .filter_map(|child| app.world.get_component::<TerrainTile>(*child).map(|t| t.clone()))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(height) =
                TerrainSurface::new(&terrain, tiles.iter()).and_then(|surface| surface.height(Vec3::new(2.0, 0.0, 1.0)))
            {
                sampled = Some(height);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        sampled,
        Some(exact_default_flat_height()),
        "terrain must still find and sample the renamed tile (0, 0) by AssetId"
    );

    // Deleting the referenced tile must also warn in Console naming the terrain.
    let before_delete_count = session.snapshot().console_entries.len();
    let delete_res = session.delete_asset(&tile_0_0_id_str);
    assert_eq!(
        delete_res.status,
        EditorCommandStatus::Succeeded,
        "{}",
        delete_res.message
    );
    let delete_warns: Vec<String> = session.snapshot().console_entries[before_delete_count..]
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Warn)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(
        delete_warns.iter().any(|msg| msg.contains(terrain_path)),
        "deleting a referenced terrain tile must warn naming {terrain_path}, got: {delete_warns:?}"
    );
}
