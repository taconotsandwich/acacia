//! RVO simulation step system. Foundation stub; filled in by the rvo /
//! ecs-systems fan-out branches.

use acacia_app::Time;
use acacia_ecs::system::param::{Res, ResMut};

use crate::rvo::RvoSimulation;

/// Advances the RVO simulation by one fixed-update step using each agent's
/// preferred velocity and writes the avoidance-adjusted velocity back to the
/// agent components.
///
/// Foundation stub: parameters are accepted to match the system signature
/// expected by the schedule; the body is intentionally empty.
pub fn rvo_system(_rvo: ResMut<RvoSimulation>, _time: Res<Time>) {
    // Foundation stub: real avoidance is implemented in the rvo branch.
}
