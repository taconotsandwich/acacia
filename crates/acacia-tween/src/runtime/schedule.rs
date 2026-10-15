use acacia_app::{App, Time};
use acacia_ecs::{FixedTimestep, Phase, ScheduleNodeKey, World};

use crate::settings::{TweenClock, TweenUpdatePhase};

const NAMESPACE: u64 = u64::from_be_bytes(*b"ACTWEEN1");
const CALLBACKS: &str = "acacia_tween_callbacks";
const EARLY: &str = "acacia_tween_early";

pub(crate) fn install(app: &mut App) {
    app.schedule.upsert_exclusive_system(
        Phase::EarlyUpdate,
        ScheduleNodeKey::new(NAMESPACE, 0),
        CALLBACKS,
        dispatch,
    );
    for (index, phase, update_phase) in [
        (1, Phase::Update, TweenUpdatePhase::Update),
        (2, Phase::FixedUpdate, TweenUpdatePhase::FixedUpdate),
        (3, Phase::LateUpdate, TweenUpdatePhase::LateUpdate),
        (4, Phase::EarlyUpdate, TweenUpdatePhase::EarlyUpdate),
    ] {
        app.schedule.upsert_exclusive_system(
            phase,
            ScheduleNodeKey::new(NAMESPACE, index),
            if update_phase == TweenUpdatePhase::EarlyUpdate {
                EARLY
            } else {
                "acacia_tween_advance"
            },
            move |world| advance(world, update_phase),
        );
    }
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, EARLY, CALLBACKS);
    app.schedule.configure_set_order(
        Phase::EarlyUpdate,
        acacia_scripting_core::time::SCRIPT_TIME_SET,
        EARLY,
    );
    #[cfg(feature = "ffi")]
    {
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, CALLBACKS, "script_network_pump");
    }
}

fn dispatch(world: &mut World) {
    // All notifications in this epoch have been processed before reporting an
    // exception. This is the same epoch the managed per-frame pump drains.
    if let Some(failure) = super::dispatch(world).into_iter().next() {
        std::panic::resume_unwind(failure);
    }
}

fn advance(world: &mut World, phase: TweenUpdatePhase) {
    let raw = if phase == TweenUpdatePhase::FixedUpdate {
        world
            .get_resource::<FixedTimestep>()
            .map(|time| f64::from(time.fixed_delta_secs))
    } else {
        None
    }
    .unwrap_or_else(|| {
        world
            .get_resource::<Time>()
            .map_or(0.0, |time| f64::from(time.delta_secs()))
    });
    let scale = world
        .get_resource::<acacia_scripting_core::time::TimeResource>()
        .map_or(1.0, |time| f64::from(time.scale));
    for (index, clock, delta) in [
        (0, TweenClock::Scaled, raw * scale),
        (1, TweenClock::Unscaled, raw),
    ] {
        // Preflight rejects the whole domain step before moving its playheads.
        // The next scheduled step retries from that state with its own delta.
        let error = super::advance(world, delta, clock, phase).err();
        let report = world
            .get_resource_mut::<super::TweenRuntime>()
            .is_some_and(|runtime| {
                let previous = &mut runtime.scheduled_errors[phase as usize * 2 + index];
                let changed = error.is_some() && *previous != error;
                *previous = error;
                changed
            });
        if report {
            tracing::error!(
                ?clock,
                ?phase,
                ?error,
                "Tween update rejected; playback state retained for the next scheduled step"
            );
        }
    }
}
