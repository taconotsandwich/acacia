//! The 2D debug overlay draws in the XY plane.

use acacia_app::App;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags};
use acacia_navigation2d::{NavMesh2D, NavigationPlugin2D, NavigationWorld2D};
use glam::Vec2;

#[test]
fn an_enabled_overlay_draws_the_loaded_nav_mesh_at_z_zero() {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(NavigationPlugin2D);
    let square = vec![
        Vec2::new(1.0, 2.0),
        Vec2::new(3.0, 2.0),
        Vec2::new(3.0, 4.0),
        Vec2::new(1.0, 4.0),
    ];
    let nav_mesh = NavMesh2D::from_convex_polygons(NavAgentTypeId::new(0), &[(square, 0)]).expect("valid square");
    acacia_navigation2d::engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld2D>(),
        NavAgentTypeId::new(0),
        nav_mesh,
    );
    let mut config = app.world.resource_mut::<NavDebugConfig>();
    config.enabled = true;
    config.flags = NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::POLYGON_EDGES;

    app.update();

    let buffer = app.world.resource::<NavDebugDrawBuffer>();
    assert_eq!(buffer.triangles.len(), 2, "one fan of a square");
    assert_eq!(buffer.lines.len(), 4, "one edge per side");
    let corners = buffer
        .triangles
        .iter()
        .flat_map(|triangle| [triangle.a, triangle.b, triangle.c])
        .chain(buffer.lines.iter().flat_map(|line| [line.a, line.b]));
    for corner in corners {
        assert_eq!(corner.z, 0.0);
        assert!((1.0..=3.0).contains(&corner.x), "{corner}");
        assert!((2.0..=4.0).contains(&corner.y), "{corner}");
    }
}
