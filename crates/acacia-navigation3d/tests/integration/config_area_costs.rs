//! Project-level area costs from [`NavigationSettings`] must flow into every
//! [`NavMeshQuery3D`] managed by [`NavigationWorld3D`] — both at startup and
//! when a navmesh loads later. Covers per-area cost overrides.

use acacia_app::App;
use acacia_ecs::FixedTimestep;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::area::NavMeshArea;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation3d::NavigationPlugin3D;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D};
use glam::Vec3;

const FIXED_DT: f32 = 1.0 / 60.0;

fn flat_quad_grid(n: usize) -> NavMesh3D {
    let cols = n + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * cols);
    for r in 0..cols {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(n * n);
    let poly_idx = |c: usize, r: usize| -> u32 { (r * n + c) as u32 };
    for r in 0..n {
        for c in 0..n {
            let mut neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            if r > 0 {
                neighbors[0] = poly_idx(c, r - 1);
            }
            if c + 1 < n {
                neighbors[1] = poly_idx(c + 1, r);
            }
            if r + 1 < n {
                neighbors[2] = poly_idx(c, r + 1);
            }
            if c > 0 {
                neighbors[3] = poly_idx(c - 1, r);
            }
            let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
            vertex_indices[0] = idx(c, r);
            vertex_indices[1] = idx(c + 1, r);
            vertex_indices[2] = idx(c + 1, r + 1);
            vertex_indices[3] = idx(c, r + 1);
            polys.push(NavMeshPolygon3D {
                vertex_indices,
                neighbors,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
        }
    }
    let area_ids = vec![AREA_WALKABLE; n * n];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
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

fn tick(app: &mut App) {
    {
        let mut fs = app.world.resource_mut::<FixedTimestep>();
        fs.accumulator = FIXED_DT;
        fs.delta_secs = FIXED_DT;
    }
    app.update();
}

#[test]
fn config_area_costs_apply_to_loaded_query_after_tick() {
    let mut app = make_test_app();

    // Install a project-level NavigationSettings with custom area costs.
    {
        let mut cfg = app.world.resource_mut::<NavigationSettings>();
        cfg.areas = vec![
            NavMeshArea {
                index: 3,
                name: "Road".to_string(),
                cost: 0.5,
            },
            NavMeshArea {
                index: 4,
                name: "Mud".to_string(),
                cost: 5.0,
            },
        ];
    }

    // Load a navmesh and tick once — the startup system should write the
    // configured costs into the query.
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(5));
    }
    tick(&mut app);

    let nav = app.world.resource::<NavigationWorld3D>();
    let query = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0)).expect("query for type 0 loaded");
    let road_cost = query.area_cost(3);
    let mud_cost = query.area_cost(4);
    assert!(
        (road_cost - 0.5).abs() < 1e-6,
        "area 3 cost should be 0.5; got {road_cost}"
    );
    assert!(
        (mud_cost - 5.0).abs() < 1e-6,
        "area 4 cost should be 5.0; got {mud_cost}"
    );
}

#[test]
fn nav_mesh_loaded_after_config_inherits_costs() {
    let mut app = make_test_app();

    // Set the config and tick once to apply.
    {
        let mut cfg = app.world.resource_mut::<NavigationSettings>();
        cfg.areas = vec![NavMeshArea {
            index: 5,
            name: "Water".to_string(),
            cost: 9.5,
        }];
    }
    tick(&mut app);

    // Load a navmesh AFTER the costs have been published.
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(7), flat_quad_grid(5));
    }
    // The freshly-loaded query should inherit the configured cost (the
    // `load_nav_mesh` accessor reads the cached config costs immediately).
    let nav = app.world.resource::<NavigationWorld3D>();
    let query = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(7)).expect("query for type 7 loaded");
    let water = query.area_cost(5);
    assert!(
        (water - 9.5).abs() < 1e-6,
        "freshly-loaded query should inherit configured cost; got {water}"
    );
}
