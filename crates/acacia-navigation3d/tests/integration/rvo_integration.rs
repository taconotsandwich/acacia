//! Integration tests for [`RvoSimulation`]: agent lifecycle, priority
//! handling, static-obstacle interactions, and neighbor cut-off behavior.

use acacia_core::Entity;
use acacia_navigation_core::{RvoAgentParams, RvoSimulation};
use glam::Vec2;

fn default_params() -> RvoAgentParams {
    RvoAgentParams {
        radius: 0.5,
        max_speed: 3.0,
        max_neighbors: 8,
        neighbor_distance: 5.0,
        priority: 50,
    }
}

#[test]
fn rvo_add_remove_agent_preserves_other_agents() {
    let mut sim = RvoSimulation::new();
    let a = Entity::new(1, 1);
    let b = Entity::new(2, 1);
    let c = Entity::new(3, 1);
    sim.add_agent(a, default_params());
    sim.add_agent(b, default_params());
    sim.add_agent(c, default_params());
    assert_eq!(sim.agent_count(), 3);

    sim.set_position(a, Vec2::new(-10.0, 0.0));
    sim.set_position(b, Vec2::new(0.0, 0.0));
    sim.set_position(c, Vec2::new(10.0, 0.0));
    sim.set_preferred_velocity(a, Vec2::new(1.0, 0.0));
    sim.set_preferred_velocity(b, Vec2::new(0.0, 1.0));
    sim.set_preferred_velocity(c, Vec2::new(-1.0, 0.0));

    sim.remove_agent(b);
    assert_eq!(sim.agent_count(), 2);
    assert!(sim.get_velocity(b).is_none());

    sim.step(0.1);

    // A and C are far apart (20 m) with neighbor_distance 5, so they
    // shouldn't see each other; preferred velocities should pass through.
    let va = sim.get_velocity(a).expect("A velocity");
    let vc = sim.get_velocity(c).expect("C velocity");
    assert!((va - Vec2::new(1.0, 0.0)).length() < 1e-3);
    assert!((vc - Vec2::new(-1.0, 0.0)).length() < 1e-3);
}

#[test]
fn rvo_priority_higher_priority_deviates_less() {
    // Two agents head-on. The priority-0 agent should deviate LESS from its
    // preferred velocity than the priority-99 agent.
    let mut sim = RvoSimulation::new();
    sim.time_horizon = 1.5;
    let a = Entity::new(1, 1);
    let b = Entity::new(2, 1);
    let mut high_priority = default_params();
    high_priority.priority = 0;
    let mut low_priority = default_params();
    low_priority.priority = 99;
    sim.add_agent(a, high_priority);
    sim.add_agent(b, low_priority);
    sim.set_position(a, Vec2::new(-2.0, 0.0));
    sim.set_position(b, Vec2::new(2.0, 0.0));
    let preferred_a = Vec2::new(2.0, 0.0);
    let preferred_b = Vec2::new(-2.0, 0.0);
    sim.set_preferred_velocity(a, preferred_a);
    sim.set_preferred_velocity(b, preferred_b);

    sim.step(0.1);

    let va = sim.get_velocity(a).unwrap();
    let vb = sim.get_velocity(b).unwrap();
    let dev_a = (va - preferred_a).length();
    let dev_b = (vb - preferred_b).length();
    assert!(
        dev_a < dev_b,
        "priority-0 agent A deviated {dev_a} from preferred, \
         priority-99 agent B deviated {dev_b} -- expected A < B. \
         va={va:?}, vb={vb:?}"
    );
}

#[test]
fn rvo_static_obstacle_blocks_agent() {
    // Agent at (0, 0) wants to move (10, 0). A wall at x=2 from (2, -5) to
    // (2, 5) should block the +x motion: after one step the velocity's x
    // component is below the unconstrained max_speed.
    let mut sim = RvoSimulation::new();
    sim.obstacle_time_horizon = 0.5;
    let mut params = default_params();
    params.max_speed = 10.0;
    params.neighbor_distance = 0.5;
    let a = Entity::new(1, 1);
    sim.add_agent(a, params);
    sim.set_position(a, Vec2::new(0.0, 0.0));
    sim.set_preferred_velocity(a, Vec2::new(10.0, 0.0));
    sim.add_static_obstacle(Vec2::new(2.0, -5.0), Vec2::new(2.0, 5.0));

    sim.step(0.1);

    let v = sim.get_velocity(a).expect("agent velocity");
    assert!(
        v.x < 10.0,
        "expected obstacle to reduce x-component of velocity, got {v:?}"
    );
}

#[test]
fn rvo_neighbor_distance_cutoff_ignores_distant_agents() {
    // Two agents 100 m apart, neighbor_distance = 10. Each should compute
    // its preferred velocity unchanged.
    let mut sim = RvoSimulation::new();
    let mut params = default_params();
    params.neighbor_distance = 10.0;
    let a = Entity::new(1, 1);
    let b = Entity::new(2, 1);
    sim.add_agent(a, params);
    sim.add_agent(b, params);
    sim.set_position(a, Vec2::new(-50.0, 0.0));
    sim.set_position(b, Vec2::new(50.0, 0.0));
    let preferred_a = Vec2::new(2.0, 0.0);
    let preferred_b = Vec2::new(-2.0, 0.0);
    sim.set_preferred_velocity(a, preferred_a);
    sim.set_preferred_velocity(b, preferred_b);

    sim.step(0.1);

    let va = sim.get_velocity(a).unwrap();
    let vb = sim.get_velocity(b).unwrap();
    assert!(
        (va - preferred_a).length() < 1e-4,
        "expected A to use preferred velocity unchanged, got {va:?}"
    );
    assert!(
        (vb - preferred_b).length() < 1e-4,
        "expected B to use preferred velocity unchanged, got {vb:?}"
    );
}

#[test]
fn rvo_get_preferred_velocity_returns_published_value() {
    let mut sim = RvoSimulation::new();
    let a = Entity::new(1, 1);
    sim.add_agent(a, default_params());
    sim.set_preferred_velocity(a, Vec2::new(2.5, -1.5));
    let v = sim
        .get_preferred_velocity(a)
        .expect("preferred velocity should be tracked");
    assert!((v - Vec2::new(2.5, -1.5)).length() < 1e-6);
}

#[test]
fn rvo_get_preferred_velocity_unknown_entity_returns_none() {
    let sim = RvoSimulation::new();
    let phantom = Entity::new(99, 1);
    assert!(sim.get_preferred_velocity(phantom).is_none());
}
