use crate::navmesh::{NavMesh3D, NavMeshPolygon};
use crate::{NavBvh, NavigationWorld};
use acacia_ecs::World;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::Vec3;

use crate::ffi::navigation_debug::{
    acacia_nav_debug_get_flags, acacia_nav_debug_get_overlay_alpha, acacia_nav_debug_set_enabled,
    acacia_nav_debug_set_flags, acacia_nav_debug_set_overlay_alpha,
};
use acacia_scripting_core::abi::{Out, out_value};

fn simple_navmesh() -> NavMesh3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ];
    let mut poly = NavMeshPolygon::default();
    poly.vertex_indices[..3].copy_from_slice(&[0, 1, 2]);
    poly.vertex_count = 3;
    poly.area = AREA_WALKABLE;
    let polys = vec![poly];
    let areas = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

fn world_with_nav(agent_type_id: u32) -> World {
    let mut world = World::new();
    let mut nav = NavigationWorld::new();
    nav.load_navmesh(agent_type_id, simple_navmesh());
    world.insert_resource(nav);
    world.insert_resource(NavDebugConfig::default());
    world.insert_resource(NavDebugDrawBuffer::new());
    world
}

#[test]
fn set_enabled_no_world_returns_error() {
    let status = acacia_nav_debug_set_enabled(1);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_enabled_round_trips() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| assert!(!world.resource::<NavDebugConfig>().enabled));

        let status = acacia_nav_debug_set_enabled(1);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.resource::<NavDebugConfig>().enabled));

        let status = acacia_nav_debug_set_enabled(0);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.resource::<NavDebugConfig>().enabled));
    })
    .expect("no world is bound");
}

#[test]
fn set_get_flags_round_trips() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        let bits = (NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::AGENT_PATHS).bits();
        let status = acacia_nav_debug_set_flags(bits);
        assert_eq!(status, StatusCode::Ok);
        let (status, out) = out_value(
            (|out| acacia_nav_debug_get_flags(out)) as for<'out> fn(Out<'out, u32>) -> StatusCode,
        );
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, bits);
    })
    .expect("no world is bound");
}

#[test]
fn set_get_overlay_alpha_clamps_to_unit_range() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_debug_set_overlay_alpha(2.0), StatusCode::Ok);
        let (status, alpha) = out_value(
            (|out| acacia_nav_debug_get_overlay_alpha(out))
                as for<'out> fn(Out<'out, f32>) -> StatusCode,
        );
        assert_eq!(status, StatusCode::Ok);
        assert!((alpha - 1.0).abs() < 1e-5);

        assert_eq!(acacia_nav_debug_set_overlay_alpha(-1.0), StatusCode::Ok);
        let (status, alpha) = out_value(
            (|out| acacia_nav_debug_get_overlay_alpha(out))
                as for<'out> fn(Out<'out, f32>) -> StatusCode,
        );
        assert_eq!(status, StatusCode::Ok);
        assert!((alpha - 0.0).abs() < 1e-5);
    })
    .expect("no world is bound");
}

#[test]
fn get_flags_null_out_reports_the_argument() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav_debug_get_flags(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_flags: null pointer");
    })
    .expect("no world is bound");
}
