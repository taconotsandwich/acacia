pub(super) unsafe extern "C" fn noop_managed_play_transition() -> i32 {
    0
}

pub(super) fn install_test_script_dispatch_scope(world: &mut acacia_ecs::World) {
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        acacia_script_cs::systems::run_script_dispatch_scope_dyn,
    ));
}

pub(super) fn install_test_managed_lifecycle_dispatcher(world: &mut acacia_ecs::World) {
    let mut dispatcher = acacia_scripting_core::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(crate::managed_scripts::test_support::accept_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
}
