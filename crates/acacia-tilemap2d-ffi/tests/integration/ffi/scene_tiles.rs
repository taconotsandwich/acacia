//! `acacia_tilemap2d_instance_at` on cells that hold no instance, and on
//! arguments it refuses.

use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_scripting_ffi::test_support::Slot;
use acacia_tilemap::TileCell2D;
use acacia_tilemap2d_ffi::acacia_tilemap2d_instance_at;
use glam::UVec2;

use super::{loaded_tileset_handle, open_def, rect, setup_world, spawn_tilemap_in};

#[test]
fn instance_at_reports_no_instance_for_a_cell_that_spawned_none() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap_in(
            tileset,
            rect(0, 0, 2, 1),
            vec![TileCell2D::new(0), TileCell2D::EMPTY],
        );

        for (x, y) in [(0, 0), (1, 0), (40, -3)] {
            let mut instance = Slot::new(FfiEntity(u64::MAX));
            let mut found = Slot::new(u8::MAX);
            assert_eq!(
                acacia_tilemap2d_instance_at(entity, x, y, instance.out(), found.out()),
                StatusCode::Ok
            );
            assert_eq!(found.get(), 0, "cell ({x}, {y})");
            assert_eq!(instance.get(), FfiEntity(0), "cell ({x}, {y})");
        }
    })
    .expect("no world is bound");
}

#[test]
fn instance_at_refuses_null_outputs_and_an_entity_without_a_tilemap() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap_in(tileset, rect(0, 0, 1, 1), vec![TileCell2D::new(0)]);
        let mut instance = Slot::new(FfiEntity(7));
        let mut found = Slot::new(7u8);

        assert_eq!(
            acacia_tilemap2d_instance_at(entity, 0, 0, Out::null(), found.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_instance: null pointer");
        assert_eq!(
            acacia_tilemap2d_instance_at(entity, 0, 0, instance.out(), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_found: null pointer");

        let bare = acacia_entity_create();
        assert_eq!(
            acacia_tilemap2d_instance_at(bare, 0, 0, instance.out(), found.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!((instance.get(), found.get()), (FfiEntity(7), 7), "a refusal writes nothing");
    })
    .expect("no world is bound");
}
