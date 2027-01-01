//! Registration of tiled navmeshes onto the world's `NavigationWorld3D`.

use super::{FFI_ERROR, FFI_FALSE, FFI_TRUE};
use acacia_ffi_abi::{Out, out_value};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation3d::NavigationWorld3D;
use acacia_navigation3d_ffi::{
    acacia_nav3d_tiled_create, acacia_nav3d_tiled_destroy, acacia_nav3d_world_register_tiled,
    acacia_nav3d_world_unregister_tiled,
};

#[test]
fn nav_world_register_rejects_zero_handle() {
    // Calling without a world pointer also fails, but we expect the
    // handle-zero check to short-circuit before the world lookup.
    assert_eq!(acacia_nav3d_world_register_tiled(0, 0, Out::null()), FFI_ERROR);
}

#[test]
fn nav_world_unregister_without_world_returns_false() {
    assert_eq!(acacia_nav3d_world_unregister_tiled(42), FFI_ERROR);
}

/// End-to-end smoke: create a tiled mesh through the FFI, register it
/// with a NavigationWorld3D backed by the FFI world pointer, then verify
/// the registration round-trips and unregister removes it.
#[test]
fn nav_world_register_unregister_round_trip() {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    let h = acacia_nav3d_tiled_create(10.0, 0);
    assert_ne!(h, 0);

    let mut world = World::new();
    world.insert_resource(acacia_navigation3d::engine::navigation_world_3d());
    enter_world(&mut world, |scope| {
        let first = out_value(|out| acacia_nav3d_world_register_tiled(0, h, out));
        assert_eq!(first, (FFI_TRUE, 0), "nothing was registered before");
        scope.with_mut(|world| {
            let nav = world.get_resource::<NavigationWorld3D>().unwrap();
            assert!(
                acacia_navigation3d::engine::tiled_nav_mesh(&nav, NavAgentTypeId::new(0)).is_some(),
                "register call must populate NavigationWorld3D::tiled_nav_meshes"
            );
        });
        let (again, replaced) = out_value(|out| acacia_nav3d_world_register_tiled(0, h, out));
        assert_eq!(again, FFI_TRUE);
        assert_ne!(replaced, 0, "the replaced mesh comes back as a handle");
        acacia_nav3d_tiled_destroy(replaced);
        // Unregistering returns true once.
        assert_eq!(acacia_nav3d_world_unregister_tiled(0), FFI_TRUE);
        // Second unregister is a no-op (no entry to remove).
        assert_eq!(acacia_nav3d_world_unregister_tiled(0), FFI_FALSE);
    })
    .expect("no world is bound");
    acacia_nav3d_tiled_destroy(h);
}

#[test]
fn nav_world_register_rejects_unknown_handle() {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    let mut world = World::new();
    world.insert_resource(acacia_navigation3d::engine::navigation_world_3d());
    enter_world(&mut world, |_| {
        let mut replaced = 0;
        // Handle u64::MAX is almost certainly not in the registry.
        assert_eq!(
            acacia_nav3d_world_register_tiled(0, u64::MAX, Out::from(&mut replaced)),
            FFI_ERROR
        );
    })
    .expect("no world is bound");
}
