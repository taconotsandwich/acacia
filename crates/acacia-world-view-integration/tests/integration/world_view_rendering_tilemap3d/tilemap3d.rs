use acacia_core::{Asset, AssetId, Quaternion, Vector3, Vector3Int};
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_test_support::world_view::node_3d;
use acacia_editor_test_support::world_view::test_world;
use acacia_mesh::cube_mesh;
use acacia_mesh::encode_mesh;
use acacia_node::NodeData;
use acacia_render3d::StaticInstanceBatches;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::asset_hydration::DEFAULT_UNLIT_ACACIADATA;
use acacia_rendering_editor::viewport::test_support::asset_hydration::configure_import_store;
use acacia_rendering_editor::viewport::test_support::asset_hydration::material_artifact;
use acacia_rendering_editor::viewport::test_support::asset_hydration::record_import_output;
use acacia_rendering_editor::viewport::test_support::moves::assert_an_edit_draws_as_a_reload;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::spawn_cube_node;
use acacia_rendering_editor::viewport::test_support::tilemap3d::batches;
use acacia_rendering_editor::viewport::test_support::tilemap3d::spawn_tilemap3d_node;
use acacia_rendering_editor::viewport::test_support::tilemap3d::tileset_artifact;
use acacia_tilemap3d::CellOrientation;
use acacia_tilemap3d::TileCell3D;
use acacia_tilemap3d::TileData3D;
use acacia_tilemap3d::Tilemap3D;
use acacia_tilemap3d::Tileset3D;
use glam::IVec3;
use glam::Quat;
use glam::Vec3;
use std::time::Duration;
use std::time::Instant;
use uuid::Uuid;

/// A project with a painted row of three cube tiles, the cube's mesh and the
/// node that draws them.
fn tilemap_project() -> (tempfile::TempDir, AssetId, NodeData) {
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
            .set_tile(Vector3Int::new(x, 0, 0), TileCell3D::new(1, CellOrientation::IDENTITY))
            .unwrap();
    }
    record_import_output(
        dir.path(),
        tile_data_id,
        &acacia_tilemap3d::engine::tile_data_3d_to_bytes(&tile_data).unwrap(),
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
    (dir, mesh_id, node)
}

#[test]
fn viewport_world_draws_a_tilemap3d_from_the_project_import_store() {
    crate::initialize_editor_registry();
    let (dir, mesh_id, node) = tilemap_project();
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
        let uploaded = renderer.app.world.resource::<StaticInstanceBatches>().draws().count();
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

#[test]
fn clicking_a_painted_cell_selects_the_tilemap3d_node() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    let tilemap = spawn_tilemap3d_node(&mut r, &[IVec3::ZERO, IVec3::new(2, 0, 0)]);

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("tilemap"));
    assert_eq!(r.pick_node_at(2.0, 2.0), None);

    r.app
        .world
        .get_component_mut::<Tilemap3D>(tilemap)
        .unwrap()
        .set_tile(Vector3Int::ZERO, TileCell3D::EMPTY)
        .unwrap();
    assert_eq!(
        r.pick_node_at(128.0, 128.0),
        None,
        "the centre ray passes the erased cell and misses (2, 0, 0)"
    );
}

#[test]
fn the_nearest_of_a_mesh_and_a_tile_wins() {
    crate::initialize_editor_registry();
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
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::splat(0.4))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(0.2))
            .to_world(),
    );
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube"),
        "the cube lies between the camera and the cell"
    );
}

#[test]
fn a_moved_tilemap3d_draws_as_a_reload_of_its_world_does() {
    crate::initialize_editor_registry();
    let (dir, _, node) = tilemap_project();
    let before = test_world(vec![node]);
    let mut moved = before.clone();
    let transform = moved.nodes[0].transform_3d.as_mut().unwrap();
    transform.position = [-2.0, -0.5, -1.0];
    transform.rotation = Quat::from_rotation_y(0.4).to_array();
    let view = || {
        let mut view = ViewportRenderer::new(64, 64);
        configure_import_store(&mut view, dir.path());
        view
    };
    assert_an_edit_draws_as_a_reload(view, &before, &moved, ViewportSurfaceKind::EditorWorld, |_| {});
}
