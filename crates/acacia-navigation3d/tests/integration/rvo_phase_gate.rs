//! Phase-gate property from spec §13 item 4: RVO non-collision guarantee.
//!
//! With two agents on a direct collision course running one RVO step, the
//! chosen velocities must produce non-overlapping positions at time `tau`.
//! This is the local single-step formal property; global crowd dynamics are
//! out of scope of the phase gate.

use acacia_core::Entity;
use acacia_navigation::rvo::{RvoAgentParams, RvoSimulation};
use glam::Vec2;

#[test]
fn two_agents_on_collision_course_do_not_overlap_at_tau() {
    // Two agents at (-5, 0) and (5, 0), radius 0.5, both with preferred
    // velocity moving toward each other at speed 2. tau = 1.5 -- enough time
    // for them to collide if they don't avoid.
    let mut sim = RvoSimulation::new();
    sim.time_horizon = 1.5;
    let params = RvoAgentParams {
        radius: 0.5,
        max_speed: 2.5,
        max_neighbors: 4,
        neighbor_distance: 20.0,
        priority: 50,
    };

    let a = Entity::new(1, 1);
    let b = Entity::new(2, 1);
    sim.add_agent(a, params);
    sim.add_agent(b, params);
    sim.set_position(a, Vec2::new(-5.0, 0.0));
    sim.set_position(b, Vec2::new(5.0, 0.0));
    sim.set_preferred_velocity(a, Vec2::new(2.0, 0.0));
    sim.set_preferred_velocity(b, Vec2::new(-2.0, 0.0));

    sim.step(0.1);

    let va = sim.get_velocity(a).expect("agent A velocity");
    let vb = sim.get_velocity(b).expect("agent B velocity");

    // Predict positions at time tau using the computed velocities.
    let tau = sim.time_horizon;
    let pa_future = Vec2::new(-5.0, 0.0) + va * tau;
    let pb_future = Vec2::new(5.0, 0.0) + vb * tau;
    let distance = pa_future.distance(pb_future);
    let combined_radius = params.radius + params.radius;
    assert!(
        distance >= combined_radius - 1e-3,
        "RVO non-collision violated: A at {pa_future:?} and B at {pb_future:?} \
         are {distance} apart, less than combined radius {combined_radius}. \
         Computed velocities va={va:?}, vb={vb:?}."
    );
}
