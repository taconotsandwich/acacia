use super::*;
use acacia_app::app::App;
use acacia_scripting_core::ScriptStorageMutationObserver;

#[test]
fn plugin_registers_dispatcher_resource() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    let dispatcher = app.world.get_resource::<ScriptDispatcher>();
    assert!(
        dispatcher.is_some(),
        "ScriptDispatcher must be registered by ScriptingPlugin"
    );
    assert!(app.world.get_resource::<ManagedDispatchTransactionCleanup>().is_some());
    assert!(app.world.get_resource::<ManagedScriptStore>().is_some());
    assert!(app.world.get_resource::<ManagedLifecycleRegistry>().is_some());
}

#[test]
fn plugin_registers_nonzero_script_storage_epoch() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    assert!(app.world.resource::<ScriptStorageEpoch>().get() > 0);
}

#[test]
fn plugin_registers_the_script_mutation_journal() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    assert!(app.world.get_resource::<ScriptMutationJournal>().is_some());
}

#[test]
fn plugin_registers_the_script_storage_mutation_observer() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    assert!(app.world.get_resource::<ScriptStorageMutationObserver>().is_some());
}

#[test]
fn plugin_dispatcher_starts_with_no_callbacks() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    let dispatcher = app.world.resource::<ScriptDispatcher>();
    assert!(dispatcher.dispatch_packet.is_none());
}

#[test]
fn plugin_fresh_world_without_script_type_map_updates_without_dispatch_index() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);

    app.update();

    assert!(
        app.world
            .get_resource::<crate::systems::ScriptDispatchIndex>()
            .is_none()
    );
}

#[test]
fn plugin_registers_clone_safe_reference_table_component() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    assert_eq!(
        ScriptReferenceTable::register(&mut app.world),
        acacia_core::ComponentTypeId::of::<ScriptReferenceTable>()
    );
}

#[test]
fn plugin_registers_clone_safe_pending_script_storage() {
    let mut app = App::new();
    app.add_plugin(ScriptingPlugin);
    assert_eq!(
        PendingScriptFields::register(&mut app.world),
        acacia_core::ComponentTypeId::of::<PendingScriptFields>()
    );
}
