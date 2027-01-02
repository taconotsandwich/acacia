//! Regression snapshot: 4 agents in a symmetric square configuration, each
//! with preferred velocity aimed at the center. After 10 RVO simulation
//! steps the computed velocities are captured to an `insta` JSON snapshot
//! so future regressions in the LP/ORCA pipeline surface as snapshot diffs.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_navigation::rvo::{RvoAgentParams, RvoSimulation};
use glam::Vec2;
use insta::assert_json_snapshot;
use serde::Serialize;

#[derive(Serialize)]
struct AgentVelocity {
    x: f32,
    z: f32,
}

#[test]
fn four_agents_in_symmetric_square_velocity_snapshot() {
    let mut sim = RvoSimulation::new();
    sim.time_horizon = 2.0;
    sim.obstacle_time_horizon = 0.5;
    let params = RvoAgentParams {
        radius: 0.5,
        max_speed: 2.0,
        max_neighbors: 4,
        neighbor_distance: 20.0,
        priority: 50,
    };

    // Square corners on a 4x4 box; each agent wants to head toward the
    // center. With max_speed = 2 they reach the center in about 1 s, then
    // collide; ORCA must spread them out instead of letting them pile up.
    let mut positions = [
        Vec2::new(-2.0, -2.0),
        Vec2::new(2.0, -2.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(-2.0, 2.0),
    ];
    let mut entities = Vec::with_capacity(4);
    for (i, &pos) in positions.iter().enumerate() {
        let e = Entity::new(i as u32, 1);
        sim.add_agent(e, params);
        sim.set_position(e, pos);
        entities.push(e);
    }

    let dt = 0.1;
    for _ in 0..10 {
        // Each agent's preferred velocity points from its current position to
        // the origin, clamped to max_speed.
        for (i, &e) in entities.iter().enumerate() {
            let direction = -positions[i].normalize_or_zero();
            sim.set_preferred_velocity(e, direction * params.max_speed);
        }
        sim.step(dt);
        // Integrate positions using the computed velocities so the
        // simulation actually progresses tick by tick.
        for (i, &e) in entities.iter().enumerate() {
            let v = sim.velocity(e).unwrap_or(Vec2::ZERO);
            positions[i] += v * dt;
            sim.set_position(e, positions[i]);
        }
    }

    let snapshot: Vec<AgentVelocity> = entities
        .iter()
        .map(|&e| {
            let v = sim.velocity(e).unwrap_or(Vec2::ZERO);
            // Quantize to 4 decimals so float noise doesn't generate
            // spurious snapshot diffs.
            AgentVelocity {
                x: (v.x * 10000.0).round() / 10000.0,
                z: (v.y * 10000.0).round() / 10000.0,
            }
        })
        .collect();
    assert_json_snapshot!(snapshot);
}
