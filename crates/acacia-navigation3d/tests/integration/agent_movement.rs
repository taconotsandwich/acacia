//! End-to-end agent steering tests. Bake a hand-authored flat navmesh,
//! spawn an agent with the runtime ECS, and tick the App to verify the
//! agent reaches its destination, observes its stopping_distance, and
//! correctly skips RVO when avoidance is disabled.

use acacia_app::App;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{Avoidance3D, NavBvh, NavigationWorld3D};
use acacia_navigation3d::{NavMeshAgent3D, NavigationPlugin3D};
use glam::{Quat, Vec3};

const FIXED_DT: f32 = 1.0 / 60.0;

fn flat_grid_nav_mesh(width: usize, depth: usize) -> NavMesh3D {
    let cols = width + 1;
    let rows = depth + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let tri = |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(width * depth * 2);
    let mut areas: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let mut na = [NavMeshPolygon3D::SENTINEL; 6];
            if r > 0 {
                na[0] = tri(c, r - 1, 1);
            }
            na[1] = tri(c, r, 1);
            if c > 0 {
                na[2] = tri(c - 1, r, 1);
            }
            polys.push(make_tri(
                [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                [na[0], na[1], na[2]],
            ));
            areas.push(AREA_WALKABLE);

            let mut nb = [NavMeshPolygon3D::SENTINEL; 6];
            if c + 1 < width {
                nb[0] = tri(c + 1, r, 0);
            }
            if r + 1 < depth {
                nb[1] = tri(c, r + 1, 0);
            }
            nb[2] = tri(c, r, 0);
            polys.push(make_tri(
                [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                [nb[0], nb[1], nb[2]],
            ));
            areas.push(AREA_WALKABLE);
        }
    }

    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

fn make_tri(verts: [u32; 3], neighbors: [u32; 3]) -> NavMeshPolygon3D {
    let mut vi = [NavMeshPolygon3D::SENTINEL; 6];
    vi[..3].copy_from_slice(&verts);
    let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
    ns[..3].copy_from_slice(&neighbors);
    NavMeshPolygon3D {
        vertex_indices: vi,
        neighbors: ns,
        vertex_count: 3,
        area: AREA_WALKABLE,
    }
}

fn make_test_app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    // Deterministic fixed delta so the navigation systems integrate at a
    // known rate regardless of wall-clock variance.
    app.add_resource(FixedTimestep {
        fixed_delta_secs: FIXED_DT,
        max_iterations: 1,
        accumulator: FIXED_DT, // ensure FixedUpdate fires immediately
        delta_secs: FIXED_DT,
        in_fixed_update: false,
        tick_count: 0,
    });
    app.add_plugin(NavigationPlugin3D);
    app
}

fn install_flat_nav_mesh(app: &mut App, width: usize, depth: usize) {
    let mesh = flat_grid_nav_mesh(width, depth);
    let mut nav = app.world.resource_mut::<NavigationWorld3D>();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), mesh);
}

fn spawn_agent_entity(app: &mut App, position: Vec3, agent: NavMeshAgent3D) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(position.to_script());
    let global = acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE);
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, agent);
    entity
}

/// Drive the schedule for `ticks` iterations. Resets the FixedTimestep
/// accumulator each iteration so exactly one FixedUpdate step runs per
/// call to `app.update()`.
fn tick(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        {
            let mut fs = app.world.resource_mut::<FixedTimestep>();
            fs.accumulator = FIXED_DT;
            fs.delta_secs = FIXED_DT;
        }
        app.update();
        // Manually propagate the (mutated) Transform3D into
        // WorldTransform3D so the next agent tick sees the updated
        // position.
        app.world.propagate_transforms_3d();
    }
}

#[test]
fn agent_reaches_destination_on_flat_nav_mesh() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 20, 20);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 15.0)).unwrap();

    let entity = spawn_agent_entity(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    // 600 ticks * (1/60 s) = 10 simulated seconds at speed 4 = 40 m of travel.
    // Distance from (1,1) to (15,15) is ~19.8 m, so 10 s is plenty.
    tick(&mut app, 600);

    let pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let goal_xz_dist = ((pos.x - 15.0).powi(2) + (pos.z - 15.0).powi(2)).sqrt();
    assert!(
        goal_xz_dist < 1.5,
        "agent at {pos:?} should be within 1.5 of (15, 0, 15); xz-distance = {goal_xz_dist}"
    );
    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert!(
        agent.has_reached_destination(),
        "agent should report destination reached"
    );
    assert!(agent.destination().is_none(), "destination should clear when reached");
}

#[test]
fn default_agent_turns_at_120_degrees_per_second() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 10, 10);

    // The agent starts facing +Z and its first heading lies further away
    // than one step's turn, so the step turns it by the default rate times
    // the step instead of snapping it onto its heading.
    let mut agent = NavMeshAgent3D::default();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(8.0, 0.0, 5.0)).unwrap();
    let entity = spawn_agent_entity(&mut app, Vec3::new(1.0, 0.0, 5.0), agent);

    tick(&mut app, 1);

    let rotation = app.world.get_component::<Transform3D>(entity).unwrap().local_rotation();
    let turned = rotation.to_glam().angle_between(Quat::IDENTITY);
    let expected = 120f32.to_radians() * FIXED_DT;
    assert!(
        (turned - expected).abs() < 1e-4,
        "one step turned {} degrees; expected {}",
        turned.to_degrees(),
        expected.to_degrees()
    );
}

#[test]
fn agent_with_avoidance_disabled_skips_rvo() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 10, 10);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(3.0).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(8.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent_entity(&mut app, Vec3::new(2.0, 0.0, 5.0), agent);

    tick(&mut app, 5);

    let rvo = &app.world.resource::<Avoidance3D>().simulation;
    assert!(
        rvo.velocity(entity).is_none(),
        "agent with avoidance disabled should not be registered in RVO"
    );
}

#[test]
fn agent_without_destination_does_not_move() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 5, 5);

    let agent = NavMeshAgent3D::default();
    let entity = spawn_agent_entity(&mut app, Vec3::new(2.5, 0.0, 2.5), agent);

    tick(&mut app, 30);

    let pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let drift = (pos.to_glam() - Vec3::new(2.5, 0.0, 2.5)).length();
    assert!(
        drift < 1e-3,
        "agent with no destination should not move; drift = {drift}"
    );
}

#[test]
fn agent_stops_within_stopping_distance() {
    // Stopping_distance gates the final waypoint arrival. With a sane
    // navmesh and high acceleration, after enough ticks the agent's
    // distance to the goal should match its stopping_distance closely.
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 10, 10);

    let stop = 0.75_f32;
    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(stop).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_auto_braking(true);
    agent.set_destination(Vector3::new(8.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent_entity(&mut app, Vec3::new(1.0, 0.0, 5.0), agent);

    tick(&mut app, 300);

    let pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    let goal_dist = ((pos.x - 8.0).powi(2) + (pos.z - 5.0).powi(2)).sqrt();
    assert!(agent.has_reached_destination(), "agent should have reported reached");
    assert!(
        goal_dist <= stop + 0.2,
        "agent stopped {goal_dist} away from goal; expected within stopping_distance + slack"
    );
}

#[test]
fn agent_with_unreachable_destination_stops_safely() {
    // No navmesh loaded for the agent type means find_path returns an
    // empty path. The agent should report zero velocity and not move.
    let mut app = make_test_app();
    // Load a navmesh for agent type 0 but the agent uses type 99.
    install_flat_nav_mesh(&mut app, 10, 10);

    let mut agent = NavMeshAgent3D::default();
    agent.set_agent_type_id(NavAgentTypeId::new(99)); // unused type
    agent.set_speed(4.0).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_destination(Vector3::new(8.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent_entity(&mut app, Vec3::new(5.0, 0.0, 5.0), agent);

    tick(&mut app, 60);

    let pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let drift = (pos.to_glam() - Vec3::new(5.0, 0.0, 5.0)).length();
    assert!(
        drift < 1e-3,
        "agent without a reachable navmesh should not move; drift = {drift}"
    );
    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert_eq!(agent.velocity(), Vector3::ZERO);
}

#[test]
fn agent_velocity_never_exceeds_configured_speed() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 10, 10);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(10.0).unwrap();
    agent.set_acceleration(1.0).unwrap(); // very slow ramp
    agent.set_avoidance_enabled(false);
    agent.set_destination(Vector3::new(8.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent_entity(&mut app, Vec3::new(1.0, 0.0, 5.0), agent);

    for _ in 0..30 {
        tick(&mut app, 1);
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        assert!(
            agent.velocity().length() <= agent.speed() + 1e-3,
            "velocity {:?} should not exceed configured speed {}",
            agent.velocity(),
            agent.speed()
        );
    }
}

#[test]
fn a_disabled_or_despawned_agent_leaves_the_avoidance_simulation() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 10, 10);

    let disabled = spawn_agent_entity(&mut app, Vec3::new(2.0, 0.0, 2.0), NavMeshAgent3D::default());
    let despawned = spawn_agent_entity(&mut app, Vec3::new(7.0, 0.0, 7.0), NavMeshAgent3D::default());
    tick(&mut app, 1);
    assert_eq!(app.world.resource::<Avoidance3D>().simulation.agent_count(), 2);

    assert!(app.world.set_component_enabled::<NavMeshAgent3D>(disabled, false));
    assert!(app.world.despawn(despawned));
    tick(&mut app, 1);

    {
        let rvo = &app.world.resource::<Avoidance3D>().simulation;
        assert!(
            rvo.velocity(disabled).is_none(),
            "a disabled agent should leave the avoidance simulation"
        );
        assert_eq!(
            rvo.agent_count(),
            0,
            "a despawned agent should leave the avoidance simulation"
        );
    }

    assert!(app.world.set_component_enabled::<NavMeshAgent3D>(disabled, true));
    tick(&mut app, 1);
    assert!(
        app.world
            .resource::<Avoidance3D>()
            .simulation
            .velocity(disabled)
            .is_some(),
        "a re-enabled agent should rejoin the avoidance simulation"
    );
}

#[test]
fn an_agent_that_opts_out_of_avoidance_leaves_the_simulation() {
    let mut app = make_test_app();
    install_flat_nav_mesh(&mut app, 10, 10);

    let entity = spawn_agent_entity(&mut app, Vec3::new(2.0, 0.0, 2.0), NavMeshAgent3D::default());
    tick(&mut app, 1);
    assert!(
        app.world
            .resource::<Avoidance3D>()
            .simulation
            .velocity(entity)
            .is_some()
    );

    app.world
        .get_component_mut::<NavMeshAgent3D>(entity)
        .unwrap()
        .set_avoidance_enabled(false);
    tick(&mut app, 1);
    assert!(
        app.world
            .resource::<Avoidance3D>()
            .simulation
            .velocity(entity)
            .is_none(),
        "an agent with avoidance disabled should leave the simulation"
    );
}
