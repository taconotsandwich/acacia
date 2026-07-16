use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::schedule::SchedulePanicCleanup;
use acacia_ecs::tags::LayerNames;

#[cfg(feature = "acacia-render2d")]
#[path = "plugin/camera2d.rs"]
mod camera2d;
#[path = "plugin/schedule.rs"]
mod schedule;

use acacia_scripting_core::dispatch::{ScriptDispatchScope, ScriptDispatcher};
use acacia_scripting_core::managed_dispatch::{
    ManagedDispatchState, ManagedDispatchTransactionCleanup,
};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{
    ManagedLifecycleRegistry, ManagedScriptStore, PendingScriptFields, ScriptMutationJournal,
    ScriptReferenceTable,
};

/// The scripting plugin. Registers the `ScriptDispatcher` resource and wires
/// dispatch systems into the scheduler for each lifecycle phase.
///
/// Lifecycle mapping (the engine has no `Startup` phase). Each phase makes a
/// single `dispatch_packet` crossing; the managed loop fans out to the
/// per-script callbacks:
/// - `Phase::Update`      -> `Start` (unstarted scripts only) + `Update`
/// - `Phase::FixedUpdate` -> `FixedUpdate`
/// - `Phase::LateUpdate`  -> `LateUpdate`
///
/// `Destroy` controls are emitted by the caller that despawns the entity; there is no
/// dedicated scheduler phase for destruction.
pub struct ScriptingPlugin;

impl Plugin for ScriptingPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "acacia-render2d")]
        camera2d::install_projection_adapters();

        app.add_resource(ScriptDispatcher::new());
        app.add_resource(ScriptDispatchScope::new(
            crate::systems::run_script_dispatch_scope_dyn,
        ));
        app.add_resource(ManagedDispatchState::default());
        app.add_resource(ManagedDispatchTransactionCleanup::new(
            crate::ffi::script::abort_expired_script_transactions,
        ));
        app.add_resource(ScriptStorageEpoch::default());
        app.add_resource(ManagedScriptStore::new());
        app.add_resource(ManagedLifecycleRegistry::new());
        app.add_resource(crate::lifecycle_graph::ManagedLifecycleFrame::default());
        app.add_resource(crate::lifecycle_graph::ManagedLifecycleGraphState::default());
        if app.world.get_resource::<SchedulePanicCleanup>().is_none() {
            app.add_resource(SchedulePanicCleanup::default());
        }
        app.world
            .resource_mut::<SchedulePanicCleanup>()
            .register(crate::lifecycle_graph::abort_lifecycle_dispatch);
        app.add_resource(ScriptMutationJournal::default());
        crate::ffi::script::install_script_storage_mutation_observer(&mut app.world);
        PendingScriptFields::register(&mut app.world);
        ScriptReferenceTable::register(&mut app.world);
        // Register the single despawn observer that fires managed script
        // teardown (OnDisable/OnDestroy) for every despawned entity, on every
        // despawn path -- including timer-delayed destroys ticked by the ECS
        // schedule, which no FFI teardown call site can reach.
        crate::systems::install_script_teardown_observer(&mut app.world);
        // Register the single clone observer that copies managed script storage
        // with neutralized handles, then stages fresh managed instances through
        // the normal pending-attach path.
        crate::systems::install_script_clone_observer(&mut app.world);
        if app.world.get_resource::<TimeResource>().is_none() {
            app.add_resource(TimeResource::default());
        }
        if app.world.get_resource::<LayerNames>().is_none() {
            app.add_resource(LayerNames::default());
        }
        schedule::install_script_schedule(app);
        crate::reconcile_managed_lifecycle_graph(app);
        schedule::configure_network_schedule_order(app);
    }
}

#[cfg(test)]
mod tests {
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
        assert!(app
            .world
            .get_resource::<ManagedDispatchTransactionCleanup>()
            .is_some());
        assert!(app.world.get_resource::<ManagedScriptStore>().is_some());
        assert!(app
            .world
            .get_resource::<ManagedLifecycleRegistry>()
            .is_some());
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
        assert!(app
            .world
            .get_resource::<ScriptStorageMutationObserver>()
            .is_some());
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

        assert!(app
            .world
            .get_resource::<crate::systems::ScriptDispatchIndex>()
            .is_none());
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

    #[test]
    fn plugin_schedule_wiring_is_split_from_resource_registration() {
        let plugin_src = include_str!("plugin.rs");
        let plugin_prefix = plugin_src
            .split("#[cfg(test)]")
            .next()
            .expect("plugin source prefix");
        let schedule_src = include_str!("plugin/schedule.rs");

        assert!(
            plugin_prefix.contains("mod schedule;"),
            "ScriptingPlugin must register a focused schedule module"
        );
        assert!(
            plugin_prefix.contains("schedule::install_script_schedule(app);"),
            "ScriptingPlugin must delegate phase wiring to the schedule module"
        );
        assert!(
            !plugin_prefix.contains("add_exclusive_system"),
            "ScriptingPlugin resource registration must not own scheduler wiring"
        );
        assert!(
            schedule_src.contains("install_script_schedule"),
            "schedule module must own scripting scheduler wiring"
        );
    }
}
