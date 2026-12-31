use acacia_app::app::App;
use acacia_app::{ApplicationSignal, ApplicationSignalCursor};
use acacia_ecs::{Phase, Resource, World};
use acacia_script_time::schedule_sets::NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET;
use acacia_script_time::time::install_script_time;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::ScriptDispatchControl;

use crate::systems::sequential::script_end_of_frame_waits;
use crate::systems::{script_active_transitions, script_application_signal, script_swap_events};

const APPLICATION_SIGNALS: &str = "script_application_signals";
const END_OF_FRAME_WAITS: &str = "script_end_of_frame_waits";

#[derive(Default)]
struct ManagedApplicationCursor(ApplicationSignalCursor);

impl Resource for ManagedApplicationCursor {}

pub(super) fn install_script_schedule(app: &mut App) {
    // The script clock. Shared with the native Rust-script host rather than owned
    // by the managed one, so a game that runs only Rust scripts still gets a live
    // `Time` -- and a game that runs both still gets exactly one driver.
    install_script_time(app);
    for hook in crate::package_hooks::schedule_hooks() {
        if let Some(install) = hook.before_dispatch {
            install(app);
        }
    }

    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "script_network_pump", |world| {
        script_swap_events(world);
    });

    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "script_active_transitions", |world| {
        script_active_transitions(world);
    });

    for hook in crate::package_hooks::schedule_hooks() {
        if let Some(install) = hook.after_transitions {
            install(app);
        }
    }

    install_application_signals(app);
    install_end_of_frame_waits(app);

    for hook in crate::package_hooks::schedule_hooks() {
        if let Some(install) = hook.after_signals {
            install(app);
        }
    }
}

/// Install the managed application-signal dispatch as a frame-end system in
/// `"script_application_signals"`.
///
/// Running at `Phase::PostRender` on rendered frames and via
/// `Schedule::end_unrendered_frame` on unrendered frames preserves two
/// invariants:
///
/// - a quit requested from `Update` still reaches scripts in the frame it was
///   requested, because the windowing backend only checks for a requested exit
///   once the frame's schedule has returned;
/// - every script that exists this frame has already run its `Start`, so an edge
///   the cursor consumes is never spent on a frame where the gate would drop it.
///
/// Teardown is despawn-driven and runs after the schedule at process exit, so
/// `OnApplicationQuit` always precedes `OnDisable`/`OnDestroy`.
///
/// The cursor lives in the crate-private [`ManagedApplicationCursor`] resource:
/// it is per-host bookkeeping (the native Rust hosts own independent ones) and
/// makes each edge fire once across rendered and unrendered frames.
fn install_application_signals(app: &mut App) {
    if app.world.get_resource::<ManagedApplicationCursor>().is_none() {
        app.world.insert_resource(ManagedApplicationCursor::default());
    }
    app.schedule
        .add_frame_end_system_to_set(APPLICATION_SIGNALS, dispatch_managed_application_signals);
}

/// Install the end of `await Acacia.EndOfFrame()` as a frame-end system, so it
/// comes in a frame that is not drawn as well. It runs before the native
/// scripts' frame-end sets, the `EndOfFrame` behaviors among them, as managed
/// scripts do in every phase.
fn install_end_of_frame_waits(app: &mut App) {
    app.schedule
        .add_frame_end_system_to_set(END_OF_FRAME_WAITS, script_end_of_frame_waits);
    app.schedule
        .configure_set_order(Phase::PostRender, APPLICATION_SIGNALS, END_OF_FRAME_WAITS);
    app.schedule.configure_set_order(
        Phase::PostRender,
        END_OF_FRAME_WAITS,
        NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET,
    );
}

fn dispatch_managed_application_signals(world: &mut World) {
    let mut cursor = world.resource::<ManagedApplicationCursor>().0;
    let signals = cursor.poll_world(world);
    // Store the consumed edges before callbacks can request more lifecycle work.
    world.resource_mut::<ManagedApplicationCursor>().0 = cursor;
    for signal in signals.into_iter().flatten() {
        let (control, mask_bit) = match signal {
            ApplicationSignal::FocusGained => (
                ScriptDispatchControl::ApplicationFocusGained,
                CallbackMask::CB_APPLICATION_FOCUS_GAINED,
            ),
            ApplicationSignal::FocusLost => (
                ScriptDispatchControl::ApplicationFocusLost,
                CallbackMask::CB_APPLICATION_FOCUS_LOST,
            ),
            ApplicationSignal::Suspended => (
                ScriptDispatchControl::ApplicationSuspended,
                CallbackMask::CB_APPLICATION_SUSPENDED,
            ),
            ApplicationSignal::Resumed => (
                ScriptDispatchControl::ApplicationResumed,
                CallbackMask::CB_APPLICATION_RESUMED,
            ),
            ApplicationSignal::LowMemory => (ScriptDispatchControl::LowMemory, CallbackMask::CB_LOW_MEMORY),
            ApplicationSignal::Quit => (
                ScriptDispatchControl::ApplicationQuit,
                CallbackMask::CB_APPLICATION_QUIT,
            ),
        };
        script_application_signal(world, control, mask_bit);
    }
}

pub(super) fn configure_network_schedule_order(app: &mut App) {
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "net_drain", "script_network_pump");
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "script_network_pump", "net_replication_apply");
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "net_replication_apply", "script_active_transitions");
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        "acacia::managed::late::finish",
        "net_replication_emit",
    );
}

#[cfg(test)]
#[path = "../tests/plugin/schedule/mod.rs"]
mod tests;
