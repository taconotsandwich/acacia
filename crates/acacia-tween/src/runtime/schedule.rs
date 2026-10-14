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
    #[cfg(feature = "ffi")]
    {
        app.schedule.configure_set_order(
            Phase::EarlyUpdate,
            acacia_scripting_core::time::SCRIPT_TIME_SET,
            EARLY,
        );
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
    #[cfg(feature = "ffi")]
    let scale = world
        .get_resource::<acacia_scripting_core::time::TimeResource>()
        .map_or(1.0, |time| f64::from(time.scale));
    #[cfg(not(feature = "ffi"))]
    let scale = 1.0;
    super::advance(world, raw * scale, TweenClock::Scaled, phase)
        .expect("engine tween update rejected its clock or notification capacity");
    super::advance(world, raw, TweenClock::Unscaled, phase)
        .expect("engine tween update rejected its clock or notification capacity");
}
