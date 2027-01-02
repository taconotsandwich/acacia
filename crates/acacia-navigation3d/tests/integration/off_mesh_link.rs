//! Integration: an agent that walks toward an off-mesh link should pause
//! at the link start, fire an `OffMeshLinkTraversal` event, and resume
//! after `complete_off_mesh_link()` is called.

use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector3};
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::area::NavAreaId;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D, OffMeshLink, OffMeshLinkTraversal};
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

fn install_mesh_with_link(app: &mut App, link: OffMeshLink) {
    let mut mesh = flat_grid_nav_mesh(20, 20);
    mesh.push_off_mesh_link(link);
    let mut nav = app.world.resource_mut::<NavigationWorld3D>();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), mesh);
}

fn spawn_agent(app: &mut App, position: Vec3, agent: NavMeshAgent3D) -> Entity {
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
fn agent_current_off_mesh_link_exposes_full_link_data() {
    // EnemyAI pattern: gameplay reads `current_off_mesh_link().tag` to
    // decide which traversal animation to play. Verify the link data
    // (start, end, tag, bidirectional) is fully populated once the agent
    // pauses at the link.
    let mut app = make_test_app();
    let link = OffMeshLink::default()
        .with_start(Vector3::new(10.0, 0.0, 5.0))
        .unwrap()
        .with_end(Vector3::new(13.0, 0.0, 5.0))
        .unwrap()
        .with_bidirectional(false)
        .with_area(NavAreaId::JUMP)
        .with_width(0.5)
        .unwrap()
        .with_tag("jump".to_string());
    install_mesh_with_link(&mut app, link);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 5.0), agent);

    // Drive forward until the agent pauses on the link.
    let mut paused_link: Option<OffMeshLink> = None;
    for _ in 0..240 {
        tick(&mut app);
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        if agent.is_on_off_mesh_link() {
            paused_link = agent.current_off_mesh_link().cloned();
            break;
        }
    }
    let paused_link = paused_link.expect("agent should pause on the off-mesh link");
    assert_eq!(paused_link.tag(), "jump");
    assert!(!paused_link.bidirectional());
    assert!((paused_link.start().x - 10.0).abs() < 1e-3);
    assert!((paused_link.end().x - 13.0).abs() < 1e-3);

    // After complete_off_mesh_link the link is cleared.
    {
        let mut agent = app.world.get_component_mut::<NavMeshAgent3D>(entity).unwrap();
        agent.complete_off_mesh_link();
    }
    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert!(agent.current_off_mesh_link().is_none());
}

#[test]
fn off_mesh_link_pauses_agent_and_fires_event() {
    let mut app = make_test_app();

    let link = OffMeshLink::default()
        .with_start(Vector3::new(10.0, 0.0, 10.0))
        .unwrap()
        .with_end(Vector3::new(12.0, 0.0, 10.0))
        .unwrap()
        .with_bidirectional(false)
        .with_area(NavAreaId::JUMP)
        .with_width(0.5)
        .unwrap()
        .with_tag("jump".to_string());
    install_mesh_with_link(&mut app, link);

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 10.0)).unwrap();

    let entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 10.0), agent);

    // Tick until the agent reaches the link start, collecting any
    // OffMeshLinkTraversal events emitted along the way. Events are
    // double-buffered: tick N's writes are readable during tick N+1, so
    // we drain after each tick to avoid losing them.
    let mut paused = false;
    let mut collected_events: Vec<OffMeshLinkTraversal> = Vec::new();
    for _ in 0..240 {
        tick(&mut app);
        let events = app
            .world
            .read_events::<OffMeshLinkTraversal>()
            .expect("event type registered");
        collected_events.extend(events.iter().cloned());
        drop(events);
        let is_on_off_mesh_link = app
            .world
            .get_component::<NavMeshAgent3D>(entity)
            .is_some_and(|agent| agent.is_on_off_mesh_link());
        if is_on_off_mesh_link {
            paused = true;
            // Tick once more to pick up the event from the pause frame.
            tick(&mut app);
            let events = app
                .world
                .read_events::<OffMeshLinkTraversal>()
                .expect("event type registered");
            collected_events.extend(events.iter().cloned());
            break;
        }
    }
    assert!(paused, "agent should pause at the off-mesh link start");
    assert!(
        collected_events.iter().any(|e| e.entity == entity && e.tag == "jump"),
        "expected at least one OffMeshLinkTraversal for entity {entity:?}; got {} events",
        collected_events.len()
    );

    // While on the link, the agent should not move horizontally.
    let pos_before = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    for _ in 0..10 {
        tick(&mut app);
    }
    let pos_after = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let drift_xz = ((pos_before.x - pos_after.x).powi(2) + (pos_before.z - pos_after.z).powi(2)).sqrt();
    assert!(
        drift_xz < 0.05,
        "agent should be stationary while on the off-mesh link; drift = {drift_xz}"
    );

    // Teleport the agent to the link end and complete the traversal --
    // mirrors what gameplay code would do.
    {
        let mut local = app.world.get_component_mut::<Transform3D>(entity).unwrap();
        local.set_local_position(Vector3::new(12.0, 0.0, 10.0));
    }
    {
        let mut agent = app.world.get_component_mut::<NavMeshAgent3D>(entity).unwrap();
        agent.complete_off_mesh_link();
    }
    app.world.propagate_transforms_3d();

    // Drive a few ticks to confirm the agent resumes moving toward the
    // destination after the off-mesh-link flag clears.
    for _ in 0..120 {
        tick(&mut app);
    }
    let pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    assert!(
        pos.x > 13.0,
        "after completing the off-mesh link the agent should resume motion toward x=15; pos = {pos:?}"
    );
}
