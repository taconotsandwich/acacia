use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::layers::RenderLayerNames;
use acacia_ecs::schedule::SchedulePanicCleanup;

#[cfg(feature = "acacia-rendering2d")]
#[path = "plugin/camera2d.rs"]
mod camera2d;
#[path = "plugin/schedule.rs"]
mod schedule;

use acacia_scripting_core::dispatch::{ScriptDispatchScope, ScriptDispatcher};
use acacia_scripting_core::managed_dispatch::{
    ManagedDispatchState, ManagedDispatchTransactionCleanup,
};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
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
        #[cfg(feature = "acacia-rendering2d")]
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
        // Register the activity observer that fires managed OnEnable/OnDisable
        // at the flush that applies a deferred node toggle, in the same frame.
        crate::systems::install_script_activity_observer(&mut app.world);
        if app.world.get_resource::<RenderLayerNames>().is_none() {
            app.add_resource(RenderLayerNames::default());
        }
        schedule::install_script_schedule(app);
        crate::reconcile_managed_lifecycle_graph(app);
        schedule::configure_network_schedule_order(app);
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
