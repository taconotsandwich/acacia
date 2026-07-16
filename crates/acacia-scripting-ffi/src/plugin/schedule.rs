use acacia_app::app::App;
use acacia_ecs::{FixedTimestep, Phase};
use acacia_scripting_core::time::TimeResource;

#[cfg(feature = "internal-physics")]
use crate::ffi::collision_events::{
    dispatch_collision_events_2d, dispatch_collision_events_3d, dispatch_trigger_events_2d,
    dispatch_trigger_events_3d,
};
#[cfg(feature = "internal-physics")]
use crate::systems::run_script_dispatch_scope;
use crate::systems::{script_active_transitions, script_swap_events};

pub(super) fn install_script_schedule(app: &mut App) {
    app.add_exclusive_system(Phase::EarlyUpdate, |world| {
        let Some(app_time) = world.get_resource::<acacia_app::Time>() else {
            return;
        };
        let delta_time = app_time.delta_secs();
        let elapsed = app_time.total_secs();
        let frame_count = app_time.frame_count();
        let fixed_delta_time = world
            .get_resource::<FixedTimestep>()
            .map(|fixed| fixed.fixed_delta_secs)
            .unwrap_or_else(|| world.resource::<TimeResource>().fixed_delta_time);
        let scale = world.resource::<TimeResource>().scale;
        let time = world.resource_mut::<TimeResource>();
        time.delta_time = delta_time * scale;
        time.elapsed = elapsed;
        time.frame_count = frame_count;
        time.fixed_delta_time = fixed_delta_time;
    });

    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "script_network_pump", |world| {
        script_swap_events(world);
    });

    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "script_active_transitions", |world| {
        script_active_transitions(world);
    });

    install_collision_event_dispatch(app);
    configure_collision_event_dispatch_order(app);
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

#[cfg(not(feature = "internal-physics"))]
fn install_collision_event_dispatch(_app: &mut App) {}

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
        "ScriptCollisionEvents2D",
        "PhysicsPublishEvents2D",
    );
}

#[cfg(not(feature = "internal-physics"))]
fn configure_collision_event_dispatch_order(_app: &mut App) {}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use acacia_app::{MinimalPlugins, Time};
    use acacia_ecs::Resource;

    use super::*;
    use crate::ScriptingPlugin;

    struct FixedDeltaObserved(f32);

    impl Resource for FixedDeltaObserved {}

    #[test]
    fn managed_fixed_time_tracks_the_authoritative_ecs_timestep() {
        let fixed_delta = 0.125;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(ScriptingPlugin);
        app.add_resource(FixedTimestep {
            fixed_delta_secs: fixed_delta,
            delta_secs: fixed_delta,
            ..FixedTimestep::new()
        });
        app.add_resource(FixedDeltaObserved(0.0));
        app.add_exclusive_system(Phase::FixedUpdate, |world| {
            let managed_delta = world.resource::<TimeResource>().fixed_delta_time;
            world.resource_mut::<FixedDeltaObserved>().0 = managed_delta;
        });
        app.world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_secs_f32(fixed_delta));

        app.update();

        assert_eq!(
            app.world.resource::<TimeResource>().fixed_delta_time,
            fixed_delta
        );
        assert_eq!(app.world.resource::<FixedDeltaObserved>().0, fixed_delta);
    }
}
