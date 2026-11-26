//! 3D RVO simulation step.

use acacia_app::Time;
use acacia_ecs::FixedTimestep;
use acacia_ecs::system::param::{Res, ResMut};

use crate::resources::Avoidance3D;

/// Advance the 3D RVO simulation once after all agent steering updates.
pub fn rvo_step_system_3d(
    mut avoidance: ResMut<Avoidance3D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|timestep| timestep.fixed_delta_secs)
        .filter(|delta| *delta > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);
    avoidance.simulation.step(dt);
}
