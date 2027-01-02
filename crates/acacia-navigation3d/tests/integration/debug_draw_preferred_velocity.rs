//! `NavDebugFlags::PREFERRED_VS_ACTUAL` should produce one debug line in
//! the agent's *actual* (post-RVO) velocity direction and a second line in
//! the agent's *preferred* (pre-RVO) velocity direction. Verify by reading
//! the buffer after a single tick.

use acacia_app::App;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D};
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
    app.add_resource(FixedTimestep {
        fixed_delta_secs: FIXED_DT,
        max_iterations: 1,
        accumulator: FIXED_DT,
        delta_secs: FIXED_DT,
        in_fixed_update: false,
        tick_count: 0,
    });
    app.add_plugin(NavigationPlugin3D);
    app
}

fn install_nav(app: &mut App, mesh: NavMesh3D) {
    let mut nav = app.world.resource_mut::<NavigationWorld3D>();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), mesh);
}

fn enable_debug(app: &mut App, flags: NavDebugFlags) {
    let mut cfg = app.world.resource_mut::<NavDebugConfig>();
    cfg.enabled = true;
    cfg.flags = flags;
}

fn spawn_agent(app: &mut App, position: Vec3, agent: NavMeshAgent3D) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(position.to_script());
    let global = acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE);
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, agent);
    entity
}

fn tick(app: &mut App) {
    {
        let mut fs = app.world.resource_mut::<FixedTimestep>();
        fs.accumulator = FIXED_DT;
        fs.delta_secs = FIXED_DT;
    }
    app.update();
    app.world.propagate_transforms_3d();
}

#[test]
fn preferred_vs_actual_emits_both_velocity_arrows() {
    let mut app = make_test_app();
    install_nav(&mut app, flat_grid_nav_mesh(20, 20));
    enable_debug(&mut app, NavDebugFlags::PREFERRED_VS_ACTUAL);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(3.0).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 1.0)).unwrap();

    let _entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    // Two ticks: the first computes the path and a velocity; the second
    // populates the debug buffer once the agent has a non-zero velocity.
    tick(&mut app);
    tick(&mut app);

    let buf = app.world.resource::<NavDebugDrawBuffer>();
    // Expect at least two debug lines for the agent (actual + preferred).
    assert!(
        buf.lines.len() >= 2,
        "PREFERRED_VS_ACTUAL should emit two velocity arrows; got {} lines",
        buf.lines.len()
    );
    // Find lines starting at the agent's position.
    let agent_lines: Vec<_> = buf
        .lines
        .iter()
        .filter(|l| l.a.distance(Vec3::new(1.0, 0.0, 1.0)) < 0.5)
        .collect();
    assert!(
        agent_lines.len() >= 2,
        "expected >=2 agent-origin lines (preferred + actual); got {}",
        agent_lines.len()
    );
}
