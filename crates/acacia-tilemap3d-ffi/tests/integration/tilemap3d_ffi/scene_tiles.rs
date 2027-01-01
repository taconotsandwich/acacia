//! `acacia_tilemap3d_instance_at` on a cell whose scene tile spawned an
//! instance, on cells that hold none, and on arguments it refuses.

use acacia_core::Vector3Int;
use acacia_core::engine::ToGlam;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_scripting_ffi::test_support::Slot;
use acacia_tilemap3d::{
    TileCell3D, TileCollision3D, TilemapPlugin3D, TilemapSceneTileChild3D, sync_tilemap_3d_scene_tiles_system,
};
use acacia_tilemap3d_ffi::acacia_tilemap3d_instance_at;

use super::{loaded_tileset, loaded_tileset_of, orientation, setup_world, spawn_tilemap, tile_def};

#[test]
fn instance_at_reports_no_instance_for_a_cell_that_spawned_none() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[(Vector3Int::ZERO, TileCell3D::new(0, orientation(0)))],
        );

        for cell in [Vector3Int::ZERO, Vector3Int::RIGHT, Vector3Int::new(40, -3, 9)] {
            let mut instance = Slot::new(FfiEntity(u64::MAX));
            let mut found = Slot::new(u8::MAX);
            assert_eq!(
                acacia_tilemap3d_instance_at(entity, cell.x, cell.y, cell.z, instance.out(), found.out()),
                StatusCode::Ok
            );
            assert_eq!(found.get(), 0, "cell {cell}");
            assert_eq!(instance.get(), FfiEntity(0), "cell {cell}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn instance_at_refuses_null_outputs_and_an_entity_without_a_tilemap() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[(Vector3Int::ZERO, TileCell3D::new(0, orientation(0)))],
        );
        let mut instance = Slot::new(FfiEntity(7));
        let mut found = Slot::new(7u8);

        assert_eq!(
            acacia_tilemap3d_instance_at(entity, 0, 0, 0, Out::null(), found.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_instance: null pointer");
        assert_eq!(
            acacia_tilemap3d_instance_at(entity, 0, 0, 0, instance.out(), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_found: null pointer");

        let bare = acacia_entity_create();
        assert_eq!(
            acacia_tilemap3d_instance_at(bare, 0, 0, 0, instance.out(), found.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            (instance.get(), found.get()),
            (FfiEntity(7), 7),
            "a refusal writes nothing"
        );
    })
    .expect("no world is bound");
}

#[test]
fn instance_at_writes_the_live_instance_a_scene_tile_spawned() {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(TilemapPlugin3D);
    let scene = acacia_core::AssetId::new();
    let file = acacia_node::parse_node_file(&format!(
        "[node_file]\nid = \"00000000-0000-0000-0000-0000000000a1\"\nname = \"Door\"\nformat_version = {}\n\n\
         [[node]]\nid = \"00000000-0000-0000-0000-000000000100\"\nname = \"Root\"\ndimension = \"3d\"\n\n\
         [node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\n\
         scale = [1.0, 1.0, 1.0]\n",
        acacia_node::NODE_FILE_FORMAT
    ))
    .expect("scene file");
    let bytes = acacia_node::binary::write::write_binary(&file).expect("packed scene");
    let staged = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_node::NodeAsset>(scene, &bytes);
    assert!(staged.get().is_some(), "staged scene must be loaded");

    let mut scene_def = tile_def(1, TileCollision3D::None);
    scene_def.scene = Some(acacia_core::AssetRef::new(scene));
    let scene_cell = Vector3Int::new(2, 0, -1);
    let entity = enter_world(&mut app.world, |_| {
        let tileset = loaded_tileset_of(vec![tile_def(0, TileCollision3D::None), scene_def]);
        spawn_tilemap(
            tileset,
            &[
                (Vector3Int::ZERO, TileCell3D::new(0, orientation(0))),
                (scene_cell, TileCell3D::new(1, orientation(0))),
            ],
        )
    })
    .expect("no world is bound");
    sync_tilemap_3d_scene_tiles_system(&mut app.world);

    let read = |world: &mut acacia_ecs::world::World, cell: Vector3Int| {
        enter_world(world, |_| {
            let mut instance = Slot::new(FfiEntity(u64::MAX));
            let mut found = Slot::new(u8::MAX);
            assert_eq!(
                acacia_tilemap3d_instance_at(entity, cell.x, cell.y, cell.z, instance.out(), found.out()),
                StatusCode::Ok
            );
            (instance.get(), found.get())
        })
        .expect("no world is bound")
    };
    assert_eq!(
        read(&mut app.world, Vector3Int::ZERO),
        (FfiEntity(0), 0),
        "the plain tile's cell"
    );
    let (instance, found) = read(&mut app.world, scene_cell);
    assert_eq!(found, 1);
    let root = acacia_core::Entity::from(instance);
    let marker = app
        .world
        .get_component::<TilemapSceneTileChild3D>(root)
        .map(|marker| (marker.tilemap, marker.cell));
    assert_eq!(marker, Some((acacia_core::Entity::from(entity), scene_cell.to_glam())));

    app.world.despawn_recursive(root);
    assert_eq!(
        read(&mut app.world, scene_cell),
        (FfiEntity(0), 0),
        "a despawned instance reads as none before the next sync"
    );
}
