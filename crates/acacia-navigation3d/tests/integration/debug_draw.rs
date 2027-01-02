//! Integration tests for `nav_debug_draw_nav_mesh_3d`. Drives the system through a
//! full `App`, asserting that flagged primitives land in the
//! `NavDebugDrawBuffer` and that the buffer is cleared each tick.

use acacia_app::App;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D, OffMeshLink};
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
fn debug_system_with_walkable_polygons_enabled_pushes_triangles() {
    let mut app = make_test_app();
    install_nav(&mut app, flat_grid_nav_mesh(4, 4));
    enable_debug(&mut app, NavDebugFlags::WALKABLE_POLYGONS);
    tick(&mut app);
    let buf = app.world.resource::<NavDebugDrawBuffer>();
    assert!(
        !buf.triangles.is_empty(),
        "WALKABLE_POLYGONS flag should populate the triangle buffer"
    );
}

#[test]
fn debug_system_disabled_leaves_buffer_empty() {
    let mut app = make_test_app();
    install_nav(&mut app, flat_grid_nav_mesh(4, 4));
    // Do not enable -- the config defaults to disabled.
    tick(&mut app);
    let buf = app.world.resource::<NavDebugDrawBuffer>();
    assert!(buf.is_empty(), "disabled config must not produce primitives");
}

#[test]
fn debug_system_with_off_mesh_links_pushes_arcs() {
    let mut app = make_test_app();
    let mut mesh = flat_grid_nav_mesh(4, 4);
    mesh.push_off_mesh_link(
        OffMeshLink::default()
            .with_start(Vector3::new(1.0, 0.0, 1.0))
            .unwrap()
            .with_end(Vector3::new(3.0, 0.0, 3.0))
            .unwrap()
            .with_bidirectional(true)
            .with_area(NavAreaId::JUMP)
            .with_width(0.5)
            .unwrap()
            .with_tag("jump".to_string()),
    );
    install_nav(&mut app, mesh);
    enable_debug(&mut app, NavDebugFlags::OFF_MESH_LINKS);
    tick(&mut app);
    let buf = app.world.resource::<NavDebugDrawBuffer>();
    assert_eq!(
        buf.arcs.len(),
        1,
        "one off-mesh link should produce one DebugArc, got {} arcs",
        buf.arcs.len()
    );
    assert!(buf.arcs[0].bidirectional);
}

#[test]
fn debug_system_with_agent_paths_pushes_lines() {
    let mut app = make_test_app();
    install_nav(&mut app, flat_grid_nav_mesh(20, 20));
    enable_debug(&mut app, NavDebugFlags::AGENT_PATHS);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(3.0).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 15.0)).unwrap();
    spawn_agent(&mut app, Vec3::new(2.0, 0.0, 2.0), agent);

    // First tick: agent computes the path (FixedUpdate before PreRender)
    // so the debug system on the same tick already sees a populated path.
    tick(&mut app);
    let buf = app.world.resource::<NavDebugDrawBuffer>();
    assert!(
        !buf.lines.is_empty(),
        "AGENT_PATHS flag should produce at least one path-line segment"
    );
}

#[test]
fn debug_buffer_cleared_each_tick() {
    let mut app = make_test_app();
    install_nav(&mut app, flat_grid_nav_mesh(4, 4));
    enable_debug(&mut app, NavDebugFlags::WALKABLE_POLYGONS);

    tick(&mut app);
    let count_after_first = app.world.resource::<NavDebugDrawBuffer>().triangles.len();
    assert!(count_after_first > 0);

    tick(&mut app);
    let count_after_second = app.world.resource::<NavDebugDrawBuffer>().triangles.len();
    assert_eq!(
        count_after_first, count_after_second,
        "second tick must replace, not append; triangle count should match"
    );
}

#[test]
fn debug_system_with_polygon_edges_pushes_lines() {
    let mut app = make_test_app();
    install_nav(&mut app, flat_grid_nav_mesh(4, 4));
    enable_debug(&mut app, NavDebugFlags::POLYGON_EDGES);
    tick(&mut app);
    let buf = app.world.resource::<NavDebugDrawBuffer>();
    assert!(
        !buf.lines.is_empty(),
        "POLYGON_EDGES flag should populate the line buffer"
    );
}
