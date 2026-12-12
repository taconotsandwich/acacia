use acacia_app::{App, Time};
use acacia_ecs::{FixedTimestep, Phase, ScheduleNodeKey, World};

use crate::settings::{TweenClock, TweenUpdatePhase};

const NAMESPACE: u64 = u64::from_be_bytes(*b"ACTWEEN\0");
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
    app.schedule.configure_set_order(Phase::EarlyUpdate, EARLY, CALLBACKS);
    #[cfg(feature = "ui")]
    {
        app.schedule.configure_set_order(
            Phase::LateUpdate,
            acacia_ui_api::motion::UI_PRE_STYLE_SET,
            "acacia_tween_advance",
        );
        app.schedule.configure_set_order(
            Phase::LateUpdate,
            "acacia_tween_advance",
            acacia_ui_api::motion::UI_STYLE_SET,
        );
    }
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, acacia_script_time::time::SCRIPT_TIME_SET, EARLY);
    #[cfg(feature = "script-bridge")]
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
    let (game_delta, real_delta) = if phase == TweenUpdatePhase::FixedUpdate {
        let fixed = world
            .get_resource::<FixedTimestep>()
            .map(|time| f64::from(time.fixed_delta_secs))
            .unwrap_or_else(|| {
                world
                    .get_resource::<Time>()
                    .map_or(0.0, |time| f64::from(time.delta_secs()))
            });
        (fixed, fixed)
    } else {
        world.get_resource::<Time>().map_or((0.0, 0.0), |time| {
            (f64::from(time.delta_secs()), f64::from(time.unscaled_delta_secs()))
        })
    };
    for (index, clock, delta) in [(0, TweenClock::GAME, game_delta), (1, TweenClock::REAL, real_delta)] {
        // Preflight rejects the whole domain step before moving its playheads.
        // The next scheduled step retries from that state with its own delta.
        let error = super::advance(world, delta, clock, phase).err();
        let report = world
            .get_resource_mut::<super::TweenRuntime>()
            .is_some_and(|runtime| runtime.scheduled_diagnostics[phase as usize * 2 + index].record(error, delta));
        if report {
            tracing::error!(
                ?clock,
                ?phase,
                ?error,
                "Tween update rejected; playback state retained for the next scheduled step"
            );
        }
    }
    let custom_clocks: smallvec::SmallVec<[acacia_core::ClockId; 4]> = world
        .get_resource::<super::TweenRuntime>()
        .map(|runtime| runtime.domain_order.custom_clocks().iter().copied().collect())
        .unwrap_or_default();
    #[cfg(feature = "ui")]
    let custom_clocks = {
        let mut custom_clocks = custom_clocks;
        if let Some(runtime) = world.get_resource::<super::TweenRuntime>() {
            runtime.ui_tracks.append_custom_clocks(&mut custom_clocks);
        }
        custom_clocks
    };
    for custom_id in custom_clocks {
        let custom_delta = if phase == TweenUpdatePhase::FixedUpdate {
            let paused_or_zero = world
                .get_resource::<Time>()
                .is_some_and(|time| time.clock(custom_id).is_none_or(|c| c.paused || c.scale == 0.0));
            if paused_or_zero { 0.0 } else { game_delta }
        } else {
            world
                .get_resource::<Time>()
                .and_then(|time| time.clock(custom_id))
                .map_or(0.0, |clock| f64::from(clock.delta_secs))
        };
        let clock = TweenClock::Clock(custom_id);
        if let Err(error) = super::advance(world, custom_delta, clock, phase) {
            tracing::error!(
                ?clock,
                ?phase,
                ?error,
                "Tween custom clock update rejected; playback state retained for the next scheduled step"
            );
        }
    }
}
