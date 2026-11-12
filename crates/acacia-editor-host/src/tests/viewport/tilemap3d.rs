use super::asset_hydration::{
    DEFAULT_UNLIT_ACACIADATA, configure_import_store, material_artifact, record_import_output,
};
use super::scene_view_picking::spawn_cube_node;
use super::*;
use acacia_core::Asset;
use acacia_render3d::StaticInstanceBatches;
use acacia_tilemap::tilemap3d::{CellOrientation, TileCell3D, TileData3D, Tilemap3D, Tileset3D};
use glam::IVec3;
use std::time::{Duration, Instant};

/// A one-tile tileset whose only part draws `mesh` with `material`, as the
/// acaciadata importer bakes it.
fn tileset_artifact(mesh: AssetId, material: AssetId) -> Vec<u8> {
    let source = format!(
        "type = \"{}\"\n\n[[tiles]]\nid = 1\n\n[[tiles.parts]]\nmesh = \"{mesh}\"\nmaterial = \"{material}\"\n",
        Tileset3D::TYPE_NAME
    );
    let value = toml::from_str::<acacia_binary::Value>(&source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

/// Every batch the world queued or drew, as (mesh, instance count).
fn batches(renderer: &ViewportRenderer) -> Vec<(AssetId, u32)> {
    renderer
        .app
        .world
        .resource::<StaticInstanceBatches>()
        .batches()
        .map(|batch| (batch.mesh.id(), batch.range.count))
        .collect()
}

#[test]
fn viewport_world_draws_a_tilemap3d_from_the_project_import_store() {
    let dir = tempfile::tempdir().unwrap();
    let mesh_id = AssetId::new();
    let material_id = AssetId::new();
    let tileset_id = AssetId::new();
    let tile_data_id = AssetId::new();
    record_import_output(
        dir.path(),
        mesh_id,
        &encode_mesh(&cube_mesh()).unwrap(),
        "acacia.mesh.mesh",
    );
    record_import_output(
        dir.path(),
        material_id,
        &material_artifact(DEFAULT_UNLIT_ACACIADATA),
        "acacia.material.unlitmaterial",
    );
    record_import_output(
        dir.path(),
        tileset_id,
        &tileset_artifact(mesh_id, material_id),
        Tileset3D::TYPE_NAME,
    );
    let mut tile_data = TileData3D::new();
    for x in 0..3 {
        tile_data
            .set_tile(
                IVec3::new(x, 0, 0),
                TileCell3D::new(1, CellOrientation::IDENTITY),
            )
            .unwrap();
    }
    record_import_output(
        dir.path(),
        tile_data_id,
        &tile_data.to_bytes().unwrap(),
        TileData3D::TYPE_NAME,
    );

    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "Tileset".to_string(),
        acacia_binary::Value::String(tileset_id.to_string()),
    );
    fields.insert(
        "TileData".to_string(),
        acacia_binary::Value::String(tile_data_id.to_string()),
    );
    let mut node = node_3d(Uuid::new_v4(), [0.0; 3]);
    node.name = "Tilemap".into();
    node.components
        .insert("Tilemap3D".to_string(), acacia_binary::Value::Table(fields));

    let mut renderer = ViewportRenderer::new(64, 64);
    configure_import_store(&mut renderer, dir.path());
    renderer.set_world(&test_world(vec![node])).unwrap();

    // The tileset, its mesh and material and the cells load in the
    // background; each frame hydrates and batches what has arrived. With a
    // GPU the batch must also upload.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        renderer.render();
        let queued = batches(&renderer).len();
        let uploaded = renderer
            .app
            .world
            .resource::<StaticInstanceBatches>()
            .draws()
            .count();
        if queued > 0 && (!renderer.gpu_ready() || uploaded == queued) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the tilemap never batched: queued={queued} uploaded={uploaded}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }

    assert_eq!(batches(&renderer), [(mesh_id, 3)]);
    let status = renderer.viewport_asset_status();
    assert_eq!((status.tilesets, status.tile_data), (1, 1));
    assert_eq!(
        (status.loading, status.failed, status.missing),
        (0, 0, 0),
        "a capture waits on the tilemap's assets and finds them loaded"
    );
}

/// A Tilemap3D node of 0.2-unit cells painted at `cells`. Its cell (0, 0, 0)
/// is centred on the origin, where the default editor camera's centre ray
/// meets the world.
fn spawn_tilemap3d_node(r: &mut ViewportRenderer, cells: &[IVec3]) -> Entity {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vec3::splat(0.2)).unwrap();
    for &cell in cells {
        tilemap
            .set_tile(cell, TileCell3D::new(1, CellOrientation::IDENTITY))
            .unwrap();
    }
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, tilemap);
    r.app.world.add_component(entity, at(Vec3::splat(-0.1)));
    r.entity_to_node.insert(entity, "tilemap".to_string());
    entity
}

#[test]
fn clicking_a_painted_cell_selects_the_tilemap3d_node() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    let tilemap = spawn_tilemap3d_node(&mut r, &[IVec3::ZERO, IVec3::new(2, 0, 0)]);

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("tilemap"));
    assert_eq!(r.pick_node_at(2.0, 2.0), None);

    r.app
        .world
        .get_component_mut::<Tilemap3D>(tilemap)
        .unwrap()
        .set_tile(IVec3::ZERO, TileCell3D::EMPTY)
        .unwrap();
    assert_eq!(
        r.pick_node_at(128.0, 128.0),
        None,
        "the centre ray passes the erased cell and misses (2, 0, 0)"
    );
}

#[test]
fn the_nearest_of_a_mesh_and_a_tile_wins() {
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_tilemap3d_node(&mut r, &[IVec3::ZERO]);
    let cube = spawn_cube_node(&mut r, "cube", Vec3::splat(-0.5), 0.2);

    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("tilemap"),
        "the cell lies between the camera and the cube"
    );

    r.app.world.add_component(
        cube,
        GlobalTransform3D {
            position: Vec3::splat(0.4),
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(0.2),
        },
    );
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube"),
        "the cube lies between the camera and the cell"
    );
}
