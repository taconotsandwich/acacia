use std::sync::Arc;

use acacia_app::{App, ApplicationFocus, ApplicationSignal, ApplicationSignalCursor};
use acacia_ecs::{IncludeInactive, Resource, World};
use acacia_script_rs::{
    native_script_application_signal_key, run_native_application_signal,
    run_native_despawn_teardown, Callback, NativeScriptRegistry,
    NATIVE_SCRIPT_APPLICATION_SIGNAL_PHASE,
};
use acacia_scripting_core::schedule_sets::NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET;

#[derive(Default)]
struct NativeApplicationCursor(ApplicationSignalCursor);

impl Resource for NativeApplicationCursor {}

pub(super) fn install_application_lifecycle(app: &mut App, registry: Arc<NativeScriptRegistry>) {
    app.world
        .insert_resource(NativeApplicationCursor::default());
    let signals = Arc::clone(&registry);
    app.schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_APPLICATION_SIGNAL_PHASE,
        native_script_application_signal_key(),
        NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET,
        move |world| dispatch_signals(world, &signals, false),
    );
    app.add_shutdown_hook("native-scripts", move |world| {
        dispatch_signals(world, &registry, true);
        detach_native_scripts(world, &registry)
    });
}

fn dispatch_signals(world: &mut World, registry: &NativeScriptRegistry, shutting_down: bool) {
    let mut cursor = world.resource::<NativeApplicationCursor>().0;
    let signals = if shutting_down {
        let focused = world
            .get_resource::<ApplicationFocus>()
            .is_some_and(|focus| focus.focused());
        cursor.poll(focused, true)
    } else {
        cursor.poll_world(world)
    };
    // Store the consumed edges before callbacks can request more lifecycle work.
    world.resource_mut::<NativeApplicationCursor>().0 = cursor;
    for signal in signals.into_iter().flatten() {
        let callback = match signal {
            ApplicationSignal::FocusGained => Callback::OnApplicationFocusGained,
            ApplicationSignal::FocusLost => Callback::OnApplicationFocusLost,
            ApplicationSignal::Quit => Callback::OnApplicationQuit,
        };
        run_native_application_signal(world, registry, callback);
    }
}

fn detach_native_scripts(world: &mut World, registry: &NativeScriptRegistry) -> Result<(), String> {
    let columns: Vec<_> = registry
        .iter()
        .filter_map(|entry| entry.component_type_id())
        .collect();
    let entities: Vec<_> = world
        .entities(IncludeInactive)
        .filter(|&entity| {
            columns
                .iter()
                .any(|&column| world.has_component_by_id(entity, column))
        })
        .collect();
    let mut failures = Vec::new();
    for entity in entities {
        // Earlier OnDestroy commands may already have despawned another target.
        if !world.is_alive(entity) {
            continue;
        }
        run_native_despawn_teardown(world, registry, entity);
        if world.is_alive(entity) {
            if let Err(error) = world.remove_components_by_id(entity, &columns) {
                failures.push(format!("remove native scripts on {entity:?}: {error}"));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}
