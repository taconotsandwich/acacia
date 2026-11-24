use acacia_app::app::App;
use acacia_app::{ApplicationSignal, ApplicationSignalCursor};
use acacia_ecs::Phase;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::ScriptDispatchControl;
use acacia_scripting_core::time::install_script_time;

#[cfg(feature = "internal-physics")]
use crate::ffi::collision_events::{
    dispatch_collision_events_2d, dispatch_collision_events_3d, dispatch_trigger_events_2d,
    dispatch_trigger_events_3d,
};
#[cfg(feature = "internal-physics")]
use crate::systems::run_script_dispatch_scope;
use crate::systems::{script_active_transitions, script_application_signal, script_swap_events};

pub(super) fn install_script_schedule(app: &mut App) {
    // The script clock. Shared with the native Rust-script host rather than owned
    // by the managed one, so a game that runs only Rust scripts still gets a live
    // `TimeResource` -- and a game that runs both still gets exactly one driver.
    install_script_time(app);
    register_package_hooks();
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

    for hook in crate::package_hooks::schedule_hooks() {
        if let Some(install) = hook.after_signals {
            install(app);
        }
    }
}

/// Install the managed application-signal dispatch at `Phase::PostRender`.
///
/// Last phase in the frame, for two reasons that agree:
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
/// The cursor lives in the system rather than in a resource: it is per-host
/// bookkeeping (the native Rust host owns a second, independent one), and owning
/// it here is what makes `OnApplicationQuit` fire exactly once however many
/// times exit is requested.
fn install_application_signals(app: &mut App) {
    let mut cursor = ApplicationSignalCursor::new();
    app.add_exclusive_system_to_set(
        Phase::PostRender,
        "script_application_signals",
        move |world| {
            for signal in cursor.poll_world(world).into_iter().flatten() {
                let (control, mask_bit) = match signal {
                    ApplicationSignal::FocusGained => (
                        ScriptDispatchControl::ApplicationFocusGained,
                        CallbackMask::CB_APPLICATION_FOCUS_GAINED,
                    ),
                    ApplicationSignal::FocusLost => (
                        ScriptDispatchControl::ApplicationFocusLost,
                        CallbackMask::CB_APPLICATION_FOCUS_LOST,
                    ),
                    ApplicationSignal::Quit => (
                        ScriptDispatchControl::ApplicationQuit,
                        CallbackMask::CB_APPLICATION_QUIT,
                    ),
                };
                script_application_signal(world, control, mask_bit);
            }
        },
    );
}

pub(super) fn configure_network_schedule_order(app: &mut App) {
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "net_drain", "script_network_pump");
    app.schedule.configure_set_order(
        Phase::EarlyUpdate,
        "script_network_pump",
        "net_replication_apply",
    );
    app.schedule.configure_set_order(
        Phase::EarlyUpdate,
        "net_replication_apply",
        "script_active_transitions",
    );
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        "acacia::managed::late::finish",
        "net_replication_emit",
    );
}

#[cfg(feature = "internal-physics")]
fn install_collision_event_dispatch(app: &mut App) {
    app.add_exclusive_system_to_set(
        Phase::FixedUpdate,
        "ScriptCollisionEvents3D",
        |world: &mut acacia_ecs::world::World| {
            run_script_dispatch_scope(world, |world| {
                dispatch_collision_events_3d(world);
                dispatch_trigger_events_3d(world);
            });
        },
    );

    app.add_exclusive_system_to_set(
        Phase::FixedUpdate,
        "ScriptCollisionEvents2D",
        |world: &mut acacia_ecs::world::World| {
            run_script_dispatch_scope(world, |world| {
                dispatch_collision_events_2d(world);
                dispatch_trigger_events_2d(world);
            });
        },
    );
}

#[cfg(feature = "internal-physics")]
fn configure_collision_event_dispatch_order(app: &mut App) {
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "PhysicsWriteback3D",
        "ScriptCollisionEvents3D",
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "PhysicsWriteback2D",
        "ScriptCollisionEvents2D",
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "ScriptCollisionEvents3D",
        "PhysicsPublishEvents3D",
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "ScriptCollisionEvents2D",
        "PhysicsPublishEvents2D",
    );
}

#[cfg(test)]
#[path = "../tests/plugin/schedule/mod.rs"]
mod tests;

#[cfg(feature = "acacia-input")]
fn install_input_schedule(app: &mut App) {
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        "script_input_providers",
        crate::systems::sequential::script_input_providers,
    );
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "script_input_providers", "input_poll");
    // InputPlugin orders its poll before this pump, so action callbacks
    // run after the poll and before Update. Scheme changes still reach
    // the next frame's dispatch: the drain takes only earlier frames.
    app.schedule.configure_set_order(
        Phase::EarlyUpdate,
        "input_poll",
        "script_active_transitions",
    );
}

fn register_package_hooks() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-animation3d")]
        {
            struct AnimationSchedule;
            crate::package_hooks::register_schedule_hooks::<AnimationSchedule>(
                crate::package_hooks::ScheduleHooks {
                    before_dispatch: Some(crate::ffi::animation::checkpoints::install),
                    ..Default::default()
                },
            );
        }
        #[cfg(feature = "acacia-input")]
        {
            struct InputSchedule;
            crate::package_hooks::register_schedule_hooks::<InputSchedule>(
                crate::package_hooks::ScheduleHooks {
                    after_transitions: Some(install_input_schedule),
                    ..Default::default()
                },
            );
        }
        #[cfg(feature = "internal-physics")]
        {
            struct CollisionSchedule;
            crate::package_hooks::register_schedule_hooks::<CollisionSchedule>(
                crate::package_hooks::ScheduleHooks {
                    after_signals: Some(|app| {
                        install_collision_event_dispatch(app);
                        configure_collision_event_dispatch_order(app);
                    }),
                    ..Default::default()
                },
            );
        }
    });
}
