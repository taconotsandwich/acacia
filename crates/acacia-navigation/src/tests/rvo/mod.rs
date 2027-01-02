use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn priority_share_equal_priorities_returns_half() {
    assert!((priority_share(50, 50) - 0.5).abs() < 1e-6);
    assert!((priority_share(99, 99) - 0.5).abs() < 1e-6);
}

#[test]
fn priority_share_high_importance_self_gets_permissive_plane() {
    // Priority 0 = "barely adjusts its velocity"; priority 99
    // = adjusts the most. The ORCA half-plane is more permissive when
    // `share` is high (the plane offset is pushed further along the
    // avoidance direction). With `share = priority_other / (sum)`, the
    // share is high when self priority is low (high importance).
    let s = priority_share(0, 99);
    assert!(s > 0.95, "priority-0 self should have permissive plane; got {s}");

    let s = priority_share(99, 0);
    assert!(s < 0.05, "priority-99 self should have restrictive plane; got {s}");
}

/// One change to a stepped simulation.
type Change = fn(&mut RvoSimulation);

/// Faster than any agent here may go, so no solve gives it.
const PLANTED: Vec2 = Vec2::new(7.0, 7.0);

fn watched() -> Entity {
    Entity::new(1, 1)
}

fn neighbour() -> Entity {
    Entity::new(2, 1)
}

/// Two standing agents beside two walls, stepped once, with [`PLANTED`] put
/// in place of the velocity the first agent's solve gave.
fn stepped_once_with_a_planted_solve() -> RvoSimulation {
    let mut simulation = RvoSimulation::new();
    simulation.add_agent(watched(), RvoAgentParams::default());
    simulation.add_agent(neighbour(), RvoAgentParams::default());
    simulation.set_position(neighbour(), Vec2::new(2.0, 0.0));
    simulation.add_static_obstacle(Vec2::new(-3.0, -1.0), Vec2::new(3.0, -1.0));
    simulation.add_static_obstacle(Vec2::new(-3.0, 4.0), Vec2::new(3.0, 4.0));
    simulation.step(1.0 / 60.0);
    assert_eq!(simulation.velocity(watched()), Some(Vec2::ZERO));
    simulation.agents[0]
        .solved
        .as_mut()
        .expect("a stepped agent has a solve")
        .velocity = PLANTED;
    simulation
}

/// The watched agent's velocity after `change` and one more step, and the
/// same from a simulation that kept no solve.
fn next_velocity_and_fresh(change: impl Fn(&mut RvoSimulation)) -> (Vec2, Vec2) {
    let mut kept = stepped_once_with_a_planted_solve();
    change(&mut kept);
    let mut fresh = kept.clone();
    for agent in &mut fresh.agents {
        agent.solved = None;
    }
    kept.step(1.0 / 60.0);
    fresh.step(1.0 / 60.0);
    (
        kept.velocity(watched()).expect("the watched agent is registered"),
        fresh.velocity(watched()).expect("the watched agent is registered"),
    )
}

#[test]
fn an_agent_whose_inputs_did_not_change_keeps_its_solve() {
    let (kept, fresh) = next_velocity_and_fresh(|_| {});

    assert_eq!(kept, PLANTED);
    assert_eq!(fresh, Vec2::ZERO);
}

#[test]
fn an_agent_solves_again_when_one_of_its_own_inputs_changes() {
    let changes: [(&str, Change); 7] = [
        ("position", |simulation| {
            simulation.set_position(watched(), Vec2::new(0.25, 0.0));
        }),
        ("velocity", |simulation| {
            simulation.agents[0].velocity = Vec2::new(0.5, 0.0)
        }),
        ("preferred velocity", |simulation| {
            simulation.set_preferred_velocity(watched(), Vec2::new(1.0, 0.0));
        }),
        ("radius", |simulation| simulation.agents[0].radius = 0.75),
        ("max speed", |simulation| simulation.agents[0].max_speed = 2.0),
        ("time horizon", |simulation| simulation.time_horizon = 3.0),
        ("obstacle time horizon", |simulation| {
            simulation.obstacle_time_horizon = 1.0
        }),
    ];
    for (name, change) in changes {
        let (kept, fresh) = next_velocity_and_fresh(change);

        assert_ne!(kept, PLANTED, "{name}");
        assert_eq!(kept, fresh, "{name}");
    }
}

#[test]
fn an_agent_solves_again_when_a_neighbour_changes() {
    let changes: [(&str, Change); 5] = [
        ("position", |simulation| {
            simulation.set_position(neighbour(), Vec2::new(2.5, 0.0));
        }),
        ("velocity", |simulation| {
            simulation.agents[1].velocity = Vec2::new(-1.0, 0.0)
        }),
        ("radius", |simulation| simulation.agents[1].radius = 0.25),
        ("priority", |simulation| simulation.agents[1].priority = 10),
        ("removal", |simulation| simulation.remove_agent(neighbour())),
    ];
    for (name, change) in changes {
        let (kept, fresh) = next_velocity_and_fresh(change);

        assert_ne!(kept, PLANTED, "{name}");
        assert_eq!(kept, fresh, "{name}");
    }
}

#[test]
fn every_agent_solves_again_when_the_obstacles_change() {
    let changes: [(&str, Change); 4] = [
        ("one more", |simulation| {
            simulation.add_static_obstacle(Vec2::new(-3.0, 4.0), Vec2::new(-3.0, -1.0));
        }),
        ("one fewer", |simulation| {
            simulation.clear_static_obstacles();
            simulation.add_static_obstacle(Vec2::new(-3.0, -1.0), Vec2::new(3.0, -1.0));
        }),
        ("the last one moved", |simulation| {
            simulation.clear_static_obstacles();
            simulation.add_static_obstacle(Vec2::new(-3.0, -1.0), Vec2::new(3.0, -1.0));
            simulation.add_static_obstacle(Vec2::new(-3.0, 4.0), Vec2::new(3.0, 5.0));
        }),
        ("the first one moved", |simulation| {
            simulation.clear_static_obstacles();
            simulation.add_static_obstacle(Vec2::new(-3.0, -2.0), Vec2::new(3.0, -1.0));
            simulation.add_static_obstacle(Vec2::new(-3.0, 4.0), Vec2::new(3.0, 4.0));
        }),
    ];
    for (name, change) in changes {
        let (kept, fresh) = next_velocity_and_fresh(change);

        assert_ne!(kept, PLANTED, "{name}");
        assert_eq!(kept, fresh, "{name}");
    }
}

#[test]
fn obstacles_cleared_and_added_back_unchanged_keep_the_solve() {
    let (kept, _) = next_velocity_and_fresh(|simulation| {
        simulation.clear_static_obstacles();
        simulation.add_static_obstacle(Vec2::new(-3.0, -1.0), Vec2::new(3.0, -1.0));
        simulation.add_static_obstacle(Vec2::new(-3.0, 4.0), Vec2::new(3.0, 4.0));
    });

    assert_eq!(kept, PLANTED);
}
