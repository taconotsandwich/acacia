use std::time::Duration;

use acacia_app::{MinimalPlugins, Time};
use acacia_ecs::{FixedTimestep, Resource};
use acacia_scripting_core::time::TimeResource;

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

#[cfg(feature = "acacia-input")]
#[path = "input_providers.rs"]
mod input_providers;
