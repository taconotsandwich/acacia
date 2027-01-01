use acacia_core::engine::ToGlam;
use std::mem::offset_of;

use acacia_core::Vector2;
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_navigation2d::{NavMesh2D, NavigationWorld2D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec2, StatusCode};

use crate::navigation_debug::{FfiNavMeshStats2D, acacia_nav2d_get_stats, acacia_nav2d_loaded_agent_types};
use acacia_navigation::agent_type::NavAgentTypeId;

fn simple_nav_mesh_2d(agent_type_id: u32) -> NavMesh2D {
    let tri = vec![Vector2::ZERO, Vector2::new(2.0, 0.0), Vector2::new(0.0, 3.0)];
    NavMesh2D::from_convex_polygons(NavAgentTypeId::new(agent_type_id), &[(tri.to_glam(), 0)]).expect("valid triangle")
}

fn world_with_nav_2d(agent_type_id: u32) -> World {
    let mut world = World::new();
    let mut nav = acacia_navigation2d::engine::navigation_world_2d();
    acacia_navigation2d::engine::load_nav_mesh(
        &mut nav,
        NavAgentTypeId::new(agent_type_id),
        simple_nav_mesh_2d(agent_type_id),
    );
    world.insert_resource(nav);
    world
}

fn unwritten_stats() -> FfiNavMeshStats2D {
    FfiNavMeshStats2D {
        estimated_bytes: 0,
        vertex_count: 99,
        polygon_count: 0,
        bounds_min: FfiVec2 { x: 0.0, y: 0.0 },
        bounds_max: FfiVec2 { x: 0.0, y: 0.0 },
    }
}

#[test]
fn loaded_agent_types_returns_count_and_writes_buffer() {
    let mut world = world_with_nav_2d(7);
    enter_world(&mut world, |_| {
        let mut buf = [0u32; 4];
        // SAFETY: `buf` holds 4 writable `u32` slots.
        let (status, required) = out_value(|out| unsafe { acacia_nav2d_loaded_agent_types(buf.as_mut_ptr(), 4, out) });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 1);
        assert_eq!(buf[0], 7);
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_truncated_reports_total_and_succeeds() {
    let mut world = world_with_nav_2d(7);
    acacia_navigation2d::engine::load_nav_mesh(
        &mut world.resource_mut::<NavigationWorld2D>(),
        NavAgentTypeId::new(8),
        simple_nav_mesh_2d(8),
    );
    enter_world(&mut world, |_| {
        let mut buf = [0u32; 1];
        // SAFETY: `buf` holds 1 writable `u32` slot.
        let (status, required) = out_value(|out| unsafe { acacia_nav2d_loaded_agent_types(buf.as_mut_ptr(), 1, out) });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 2);
        assert_eq!(buf[0], 7);
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_null_required_reports_the_argument() {
    let mut world = world_with_nav_2d(7);
    enter_world(&mut world, |_| {
        // SAFETY: a null buffer is a size query and is never written.
        let status = unsafe { acacia_nav2d_loaded_agent_types(std::ptr::null_mut(), 0, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_required: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_null_buffer_reports_the_count() {
    let mut world = world_with_nav_2d(7);
    enter_world(&mut world, |_| {
        for capacity in [0, 4] {
            // SAFETY: a null buffer is a size query and is never written.
            let (status, required) =
                out_value(|out| unsafe { acacia_nav2d_loaded_agent_types(std::ptr::null_mut(), capacity, out) });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(required, 1);
        }
    })
    .expect("no world is bound");
}

#[test]
fn get_stats_populates_struct() {
    let mut world = world_with_nav_2d(0);
    enter_world(&mut world, |_| {
        let mut stats = unwritten_stats();
        let ok = acacia_nav2d_get_stats(0, Out::from(&mut stats));
        assert_eq!(ok, 1);
        assert_eq!(stats.polygon_count, 1);
        assert_eq!(stats.vertex_count, 3);
        assert!(stats.estimated_bytes > 0);
        assert_eq!(stats.bounds_min, FfiVec2 { x: 0.0, y: 0.0 });
        assert_eq!(stats.bounds_max, FfiVec2 { x: 2.0, y: 3.0 });
    })
    .expect("no world is bound");
}

#[test]
fn get_stats_unknown_agent_returns_zero() {
    let mut world = world_with_nav_2d(0);
    enter_world(&mut world, |_| {
        let mut stats = unwritten_stats();
        let ok = acacia_nav2d_get_stats(99, Out::from(&mut stats));
        assert_eq!(ok, 0);
        assert_eq!(stats.vertex_count, 99);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_nav_mesh_stats_2d_layout_matches_bindgen() {
    assert_eq!(std::mem::size_of::<FfiNavMeshStats2D>(), 32);
    assert_eq!(std::mem::align_of::<FfiNavMeshStats2D>(), 8);
    assert_eq!(
        [
            offset_of!(FfiNavMeshStats2D, estimated_bytes),
            offset_of!(FfiNavMeshStats2D, vertex_count),
            offset_of!(FfiNavMeshStats2D, polygon_count),
            offset_of!(FfiNavMeshStats2D, bounds_min),
            offset_of!(FfiNavMeshStats2D, bounds_max),
        ],
        [0, 8, 12, 16, 24]
    );
}
