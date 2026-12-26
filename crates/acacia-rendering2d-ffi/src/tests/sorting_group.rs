use super::*;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

fn setup() -> World {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();

    crate::register();
    let mut world = World::new();
    world.register_component::<SortingGroup>("SortingGroup");
    world
}

#[test]
fn immediate_and_deferred_sorting_group_round_trip() {
    let mut world = setup();
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);

    enter_world(&mut world, |scope| {
        let mut layer = 0_u8;
        let mut order = 0_i16;
        assert_eq!(
            acacia_sorting_group_get_sort_layer(ffi_entity, Out::from(&mut layer)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_sorting_group_set_sort_layer(ffi_entity, 4),
            StatusCode::ComponentNotFound
        );
        scope.with_mut(|w| {
            w.add_component(entity, SortingGroup::default());
            assert_eq!(managed_component_exists(w, entity, 88), Some(true));
        });

        assert_eq!(acacia_sorting_group_set_sort_layer(ffi_entity, 4), StatusCode::Ok);
        assert_eq!(acacia_sorting_group_set_sort_order(ffi_entity, -12), StatusCode::Ok);
        assert_eq!(
            acacia_sorting_group_get_sort_layer(ffi_entity, Out::from(&mut layer)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sorting_group_get_sort_order(ffi_entity, Out::from(&mut order)),
            StatusCode::Ok
        );
        assert_eq!((layer, order), (4, -12));

        // Null pointer diagnostics.
        assert_eq!(
            acacia_sorting_group_get_sort_layer(ffi_entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sorting_group_get_sort_order(ffi_entity, Out::null()),
            StatusCode::InvalidArgument
        );
    });

    // Deferred read-your-writes and flush.
    let e2 = world.spawn();
    world.add_component(e2, SortingGroup::default());
    let ffi_e2 = FfiEntity::from(e2);
    enter_world(&mut world, |scope| {
        begin_script_overlay();
        enter_deferred();
        assert_eq!(acacia_sorting_group_set_sort_layer(ffi_e2, 9), StatusCode::Ok);
        assert_eq!(acacia_sorting_group_set_sort_order(ffi_e2, 33), StatusCode::Ok);
        scope.with_mut(|w| assert_eq!(managed_component_exists(w, e2, 88), Some(true)));

        let mut layer = 0_u8;
        let mut order = 0_i16;
        assert_eq!(
            acacia_sorting_group_get_sort_layer(ffi_e2, Out::from(&mut layer)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sorting_group_get_sort_order(ffi_e2, Out::from(&mut order)),
            StatusCode::Ok
        );
        assert_eq!((layer, order), (9, 33));
        exit_deferred();
        end_script_overlay();
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let group = world.get_component::<SortingGroup>(e2).expect("flushed SortingGroup");
    assert_eq!(group.sort_layer(), SortLayer::new(9));
    assert_eq!(group.sort_order(), SortOrder::new(33));
}
