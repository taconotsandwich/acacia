//! `acacia_tilemap3d_instance_at` on cells that hold no instance, and on
//! arguments it refuses.

use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_scripting_ffi::test_support::Slot;
use acacia_tilemap3d::TileCell3D;
use acacia_tilemap3d_ffi::acacia_tilemap3d_instance_at;
use glam::IVec3;

use super::{loaded_tileset, orientation, setup_world, spawn_tilemap};

#[test]
fn instance_at_reports_no_instance_for_a_cell_that_spawned_none() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[(IVec3::ZERO, TileCell3D::new(0, orientation(0)))]);

        for cell in [IVec3::ZERO, IVec3::X, IVec3::new(40, -3, 9)] {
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
        let entity = spawn_tilemap(loaded_tileset(), &[(IVec3::ZERO, TileCell3D::new(0, orientation(0)))]);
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
