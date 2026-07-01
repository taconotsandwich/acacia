use acacia_app::app::App;
use acacia_ecs::Phase;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::time::TimeResource;

use crate::systems::{
    script_active_transitions, script_fixed_update, script_late_update, script_swap_events,
    script_update,
};

pub(super) fn install_script_schedule(app: &mut App) {
    app.add_exclusive_system(Phase::EarlyUpdate, |world| {
        let Some(app_time) = world.get_resource::<acacia_app::Time>() else {
            return;
        };
        let delta_time = app_time.delta_secs();
        let elapsed = app_time.total_secs();
        let frame_count = app_time.frame_count();
        let fixed_delta_time = world.resource::<TimeResource>().fixed_delta_time;
        let scale = world.resource::<TimeResource>().scale;
        let time = world.resource_mut::<TimeResource>();
        time.delta_time = delta_time * scale;
        time.elapsed = elapsed;
        time.frame_count = frame_count;
        time.fixed_delta_time = fixed_delta_time;
    });

    app.add_exclusive_system(Phase::EarlyUpdate, |world| {
        script_swap_events(world);
    });

    app.add_exclusive_system(Phase::EarlyUpdate, |world| {
        script_active_transitions(world);
    });

    app.add_exclusive_system(Phase::Update, |world| {
        let has_start = world.resource::<ScriptDispatcher>().on_start.is_some();
        let has_update = world.resource::<ScriptDispatcher>().on_update.is_some();
        if has_start || has_update {
            let dt = world.resource::<TimeResource>().delta_time;
            script_update(world, dt);
        }
    });

    app.add_exclusive_system(Phase::FixedUpdate, |world| {
        let has_fixed = world
            .resource::<ScriptDispatcher>()
            .on_fixed_update
            .is_some();
        if has_fixed {
            let fdt = world.resource::<TimeResource>().fixed_delta_time;
            script_fixed_update(world, fdt);
        }
    });

    app.add_exclusive_system(Phase::LateUpdate, |world| {
        let has_late = world
            .resource::<ScriptDispatcher>()
            .on_late_update
            .is_some();
        if has_late {
            let dt = world.resource::<TimeResource>().delta_time;
            script_late_update(world, dt);
        }
    });
}
