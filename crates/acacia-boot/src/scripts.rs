use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_app::{App, AppExit, ApplicationSignal, ApplicationSignalCursor};
use acacia_ecs::{IncludeInactive, Resource, World};
use acacia_script_host::{
    access::EventAccessRegistry, access::ResourceAccessRegistry, access::resolve_script_access,
    application::run_native_application_signal, attach::attach_pending_native_scripts, mask::Callback,
    parallel::install_declared_script_nodes, registry::NativeDataRegistry, registry::NativeScriptRegistry,
    registry::register_linked_native, runners::run_native_fixed_update, runners::run_native_late_update,
    runners::run_native_update, schedule::NATIVE_SCRIPT_FIXED_UPDATE_PHASE, schedule::NATIVE_SCRIPT_LATE_UPDATE_PHASE,
    schedule::NATIVE_SCRIPT_UPDATE_PHASE, schedule::native_script_application_signal_key,
    schedule::native_script_fixed_update_key, schedule::native_script_late_update_key,
    schedule::native_script_update_key, storage::register_script_components,
    teardown::install_native_script_teardown_observer, transitions::install_native_script_activity_observer,
};
use acacia_script_time::schedule_sets::{
    NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET,
    NATIVE_SCRIPTS_UPDATE_SET,
};
use acacia_script_time::time::install_script_time;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceFieldRegistry},
    acacia_scripting_core::NativeScriptClaims,
};

use crate::BootError;

#[derive(Default)]
struct BootApplicationCursor(ApplicationSignalCursor);
impl Resource for BootApplicationCursor {}

pub struct NativeScriptRegistryHandle(pub Arc<NativeScriptRegistry>);
impl Resource for NativeScriptRegistryHandle {}

pub struct NativeDataRegistryHandle(pub Arc<NativeDataRegistry>);
impl Resource for NativeDataRegistryHandle {}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AttachFailures(pub Vec<String>);
impl Resource for AttachFailures {}

/// Register every `#[script]` and `#[data]` type linked into this host and wire
/// the surviving registries into `app`.
///
/// A no_std host and the game scripts it boots are one cargo graph, so the
/// records are read straight out of this binary's own slices. There is no ABI
/// seam to revision-check and no raw manifest pointer to trust: the whole
/// registration is safe, all-or-nothing code.
pub fn wire_scripts(app: &mut App) -> Result<(), BootError> {
    let mut registry = NativeScriptRegistry::new();
    let mut data_registry = NativeDataRegistry::new();
    register_linked_native(&mut registry, &mut data_registry, None)
        .map_err(|error| BootError::Scripts(error.to_string()))?;

    let data_handle = Arc::new(data_registry);
    if registry.is_empty() {
        app.world.insert_resource(NativeDataRegistryHandle(data_handle));
        ensure_attach_failures(&mut app.world);
        return Ok(());
    }

    let mut claims = NativeScriptClaims::new();
    for entry in registry.iter() {
        claims.insert(entry.type_id(), entry.name().as_str());
    }
    app.world.insert_resource(claims);

    let native_reference_fields = registry
        .script_reference_fields()
        .map_err(|error| BootError::Scripts(error.to_string()))?;
    let mut reference_fields = app
        .world
        .get_resource::<ScriptReferenceFieldRegistry>()
        .map(|fields| fields.clone())
        .unwrap_or_default();
    reference_fields
        .merge(&native_reference_fields)
        .map_err(|error| BootError::Scripts(error.to_string()))?;

    register_script_components(&mut app.world, &mut registry).map_err(|error| BootError::Scripts(error.to_string()))?;
    registry.set_resource_access(build_resource_access_registry());
    registry.set_event_access(build_event_access_registry());
    resolve_script_access(&app.world, &mut registry).map_err(|error| BootError::Scripts(error.to_string()))?;
    app.world.insert_resource(reference_fields);

    install_script_time(app);
    install_declared_script_nodes(&mut app.schedule, &registry);

    let handle = Arc::new(registry);
    install_native_script_teardown_observer(&mut app.world, handle.clone());
    install_native_script_activity_observer(&mut app.world, handle.clone());
    install_lifecycle_systems(app, &handle);
    acacia_script_host::behavior::install_behavior_systems(&mut app.schedule, handle.clone());
    app.world.insert_resource(NativeScriptRegistryHandle(handle));
    app.world.insert_resource(NativeDataRegistryHandle(data_handle));
    ensure_attach_failures(&mut app.world);
    Ok(())
}

fn build_resource_access_registry() -> ResourceAccessRegistry {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<AppExit>();
    resources.register::<acacia_app::Time>();
    resources
}

fn build_event_access_registry() -> EventAccessRegistry {
    let mut events = EventAccessRegistry::new();
    events.register::<acacia_events::EngineEvent>();
    events
}

fn install_lifecycle_systems(app: &mut App, handle: &Arc<NativeScriptRegistry>) {
    let update = handle.clone();
    app.schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_UPDATE_PHASE,
        native_script_update_key(),
        NATIVE_SCRIPTS_UPDATE_SET,
        move |world| {
            run_native_update(world, &update);
        },
    );

    let fixed = handle.clone();
    app.schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        native_script_fixed_update_key(),
        NATIVE_SCRIPTS_FIXED_UPDATE_SET,
        move |world| {
            run_native_fixed_update(world, &fixed);
        },
    );

    let late = handle.clone();
    app.schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_LATE_UPDATE_PHASE,
        native_script_late_update_key(),
        NATIVE_SCRIPTS_LATE_UPDATE_SET,
        move |world| {
            run_native_late_update(world, &late);
        },
    );

    // Per-host bookkeeping in a crate-private resource: each signal edge fires
    // once across rendered (`PostRender`) and unrendered (`end_unrendered_frame`)
    // frames, and upserting by key replaces the frame-end entry in place.
    if app.world.get_resource::<BootApplicationCursor>().is_none() {
        app.world.insert_resource(BootApplicationCursor::default());
    }
    app.schedule.upsert_frame_end_system(
        native_script_application_signal_key(),
        NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET,
        dispatch_boot_application_signals,
    );
}

fn dispatch_boot_application_signals(world: &mut World) {
    let Some(registry) = world
        .get_resource::<NativeScriptRegistryHandle>()
        .map(|handle| handle.0.clone())
    else {
        return;
    };
    let mut cursor = world.resource::<BootApplicationCursor>().0;
    let signals = cursor.poll_world(world);
    // Store the consumed edges before callbacks can request more lifecycle work.
    world.resource_mut::<BootApplicationCursor>().0 = cursor;
    for signal in signals.into_iter().flatten() {
        let callback = match signal {
            ApplicationSignal::FocusGained => Callback::OnApplicationFocusGained,
            ApplicationSignal::FocusLost => Callback::OnApplicationFocusLost,
            ApplicationSignal::Suspended => Callback::OnApplicationSuspended,
            ApplicationSignal::Resumed => Callback::OnApplicationResumed,
            ApplicationSignal::LowMemory => Callback::OnLowMemory,
            ApplicationSignal::Quit => Callback::OnApplicationQuit,
        };
        run_native_application_signal(world, &registry, callback);
    }
}

pub fn route_pending_scripts(world: &mut World) {
    ensure_attach_failures(world);
    let handle = world
        .get_resource::<NativeScriptRegistryHandle>()
        .map(|handle| handle.0.clone());
    if let Some(handle) = handle {
        let report = attach_pending_native_scripts(world, &handle);
        for failure in report.failures {
            record_failure(
                world,
                alloc::format!("{} on entity {:?}: {:?}", failure.script, failure.entity, failure.error),
            );
        }
    }

    let mut unknown = Vec::new();
    world.for_each_component::<PendingScriptFields>(IncludeInactive, |entity, pending| {
        for name in pending.scripts.keys() {
            unknown.push(alloc::format!("unknown authored script '{name}' on entity {entity:?}"));
        }
    });
    unknown.sort();
    for failure in unknown {
        record_failure(world, failure);
    }
}

struct PendingScriptAttachPass;

pub fn install_pending_script_attach_pass(app: &mut App) {
    ensure_attach_failures(&mut app.world);
    if app.schedule.insert_marker::<PendingScriptAttachPass>() {
        app.schedule.add_frame_end_system(route_pending_scripts);
    }
}

pub fn native_script_registry(app: &App) -> Option<Arc<NativeScriptRegistry>> {
    app.world
        .get_resource::<NativeScriptRegistryHandle>()
        .map(|handle| handle.0.clone())
}

pub fn native_data_registry(app: &App) -> Option<Arc<NativeDataRegistry>> {
    app.world
        .get_resource::<NativeDataRegistryHandle>()
        .map(|handle| handle.0.clone())
}

fn ensure_attach_failures(world: &mut World) {
    if world.get_resource::<AttachFailures>().is_none() {
        world.insert_resource(AttachFailures::default());
    }
}

fn record_failure(world: &mut World, failure: String) {
    let mut failures = world.resource_mut::<AttachFailures>();
    if !failures.0.contains(&failure) {
        tracing::warn!("{failure}");
        failures.0.push(failure);
    }
}
