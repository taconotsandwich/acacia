use acacia_app::{App, ApplicationFocus, ApplicationLifecycle, ApplicationSignal, ApplicationSignalCursor};
use acacia_ecs::{Resource, World};
use acacia_script_host::{
    application::run_native_application_signal, mask::Callback, registry::NativeScriptRegistry,
    schedule::native_script_application_signal_key, teardown::run_native_despawn_teardown,
};
use acacia_script_time::schedule_sets::NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET;

#[derive(Default)]
struct NativeApplicationCursor(ApplicationSignalCursor);

impl Resource for NativeApplicationCursor {}

struct NativeShutdownHook;

pub(super) fn install_application_lifecycle(app: &mut App) {
    if app.world.get_resource::<NativeApplicationCursor>().is_none() {
        app.world.insert_resource(NativeApplicationCursor::default());
    }
    app.schedule.upsert_frame_end_system(
        native_script_application_signal_key(),
        NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET,
        dispatch_native_application_signals,
    );
    if app.schedule.insert_marker::<NativeShutdownHook>() {
        app.add_shutdown_hook("native-scripts", |world| {
            let Some(registry) = super::native_script_registry_for_world(world) else {
                return Ok(());
            };
            dispatch_signals(world, &registry, true);
            let detached = detach_native_scripts(world, &registry);
            end_rust_input_session(world);
            detached?;
            Ok(())
        });
    }
}

fn dispatch_native_application_signals(world: &mut World) {
    let Some(registry) = super::native_script_registry_for_world(world) else {
        return;
    };
    dispatch_signals(world, &registry, false);
}

/// End the Rust scripts' input session once they are detached, as a C#
/// session ends with its scripts: the contexts they pushed and the text
/// sessions they began go with them.
fn end_rust_input_session(_world: &mut World) {
    #[cfg(feature = "acacia-input")]
    if let Some(mut input) = _world.get_resource_mut::<acacia_input::Input>() {
        acacia_input::engine::InputState::of_mut(&mut input)
            .end_script_session(acacia_input::engine::RUST_SCRIPT_SESSION);
    }
}

fn dispatch_signals(world: &mut World, registry: &NativeScriptRegistry, shutting_down: bool) {
    let mut cursor = world.resource::<NativeApplicationCursor>().0;
    let signals = if shutting_down {
        let focus = world
            .get_resource::<ApplicationFocus>()
            .map_or_else(Default::default, |focus| *focus);
        let lifecycle = world
            .get_resource::<ApplicationLifecycle>()
            .map_or_else(Default::default, |lifecycle| *lifecycle);
        cursor.poll(focus, lifecycle, true)
    } else {
        cursor.poll_world(world)
    };
    // Store the consumed edges before callbacks can request more lifecycle work.
    world.resource_mut::<NativeApplicationCursor>().0 = cursor;
    for signal in signals.into_iter().flatten() {
        let callback = match signal {
            ApplicationSignal::FocusGained => Callback::OnApplicationFocusGained,
            ApplicationSignal::FocusLost => Callback::OnApplicationFocusLost,
            ApplicationSignal::Suspended => Callback::OnApplicationSuspended,
            ApplicationSignal::Resumed => Callback::OnApplicationResumed,
            ApplicationSignal::LowMemory => Callback::OnLowMemory,
            ApplicationSignal::Quit => Callback::OnApplicationQuit,
        };
        run_native_application_signal(world, registry, callback);
    }
}

fn detach_native_scripts(world: &mut World, registry: &NativeScriptRegistry) -> Result<(), String> {
    let columns: Vec<_> = registry.iter().filter_map(|entry| entry.component_type_id()).collect();
    let entities: Vec<_> = world
        .entities()
        .filter(|&entity| columns.iter().any(|&column| world.has_component_by_id(entity, column)))
        .collect();
    let mut failures = Vec::new();
    for entity in entities {
        // Earlier OnDestroy commands may already have despawned another target.
        if !world.is_alive(entity) {
            continue;
        }
        run_native_despawn_teardown(world, registry, entity);
        if world.is_alive(entity)
            && let Err(error) = world.remove_components_by_id(entity, &columns)
        {
            failures.push(format!("remove native scripts on {entity:?}: {error}"));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}
