use acacia_app::Time;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::FixedTimestep;
use acacia_navigation2d::{integrate_rvo_agents_2d, RvoAgentQuery2D};
use acacia_navigation3d::systems::{integrate_rvo_agents_3d, RvoAgentQuery3D};

use crate::RvoSimulation;

pub fn rvo_system(
    agents_3d: RvoAgentQuery3D<'_>,
    agents_2d: RvoAgentQuery2D<'_>,
    mut rvo: ResMut<RvoSimulation>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|timestep| timestep.fixed_delta_secs)
        .filter(|delta| *delta > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);

    rvo.step(dt);
    integrate_rvo_agents_3d(agents_3d, &rvo, dt);
    integrate_rvo_agents_2d(agents_2d, &rvo, dt);
}
