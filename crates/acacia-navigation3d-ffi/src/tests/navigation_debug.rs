use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, glam_slice};
use acacia_ecs::World;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec3, StatusCode};

use crate::navigation_debug::{FfiNavMeshStats3D, acacia_nav3d_get_stats, acacia_nav3d_loaded_agent_types};
use acacia_ffi_abi::{Out, out_value};
use acacia_navigation::agent_type::NavAgentTypeId;

fn simple_nav_mesh() -> NavMesh3D {
    let vertices = vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 0.0, 1.0),
    ];
    let mut poly = NavMeshPolygon3D::default();
    poly.vertex_indices[..3].copy_from_slice(&[0, 1, 2]);
    poly.vertex_count = 3;
    poly.area = AREA_WALKABLE;
    let polys = vec![poly];
    let areas = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, glam_slice(&vertices));
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices.to_glam(), polys, areas, bvh);
    mesh
}

fn world_with_nav(agent_type_id: u32) -> World {
    let mut world = World::new();
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(agent_type_id), simple_nav_mesh());
    world.insert_resource(nav);
    world.insert_resource(NavDebugConfig::default());
    world.insert_resource(NavDebugDrawBuffer::new());
    world
}

#[test]
fn loaded_agent_types_returns_count_and_writes_buffer() {
    let mut world = world_with_nav(7);
    enter_world(&mut world, |_| {
        let mut buf = [0u32; 4];
        // SAFETY: `buf` holds 4 writable `u32` slots.
        let (status, required) = out_value(|out| unsafe { acacia_nav3d_loaded_agent_types(buf.as_mut_ptr(), 4, out) });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 1);
        assert_eq!(buf[0], 7);
    })
    .expect("no world is bound");
}

/// Regression: a truncated read that needs two slots used to return `-2`,
/// the same value as an invalid argument. It now succeeds and reports the
/// total through `out_required`.
#[test]
fn loaded_agent_types_truncated_reports_the_total_and_succeeds() {
    let mut world = world_with_nav(7);
    acacia_navigation3d::engine::load_nav_mesh(
        &mut world.resource_mut::<NavigationWorld3D>(),
        NavAgentTypeId::new(8),
        simple_nav_mesh(),
    );
    enter_world(&mut world, |_| {
        let mut buf = [0u32; 1];
        // SAFETY: `buf` holds 1 writable `u32` slot.
        let (status, required) = out_value(|out| unsafe { acacia_nav3d_loaded_agent_types(buf.as_mut_ptr(), 1, out) });
        assert_eq!(status, StatusCode::Ok, "truncation is not an error");
        assert_eq!(required, 2);
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_null_required_reports_the_argument() {
    let mut world = world_with_nav(7);
    enter_world(&mut world, |_| {
        // SAFETY: a null buffer is a size query and is never written.
        let status = unsafe { acacia_nav3d_loaded_agent_types(std::ptr::null_mut(), 0, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_required: null pointer");
    })
    .expect("no world is bound");
}

/// Stats no export writes: `vertex_count` is 99 and every other field is zero.
fn unwritten_stats() -> FfiNavMeshStats3D {
    FfiNavMeshStats3D {
        estimated_bytes: 0,
        vertex_count: 99,
        polygon_count: 0,
        off_mesh_link_count: 0,
        _padding: 0,
        bounds_min: FfiVec3 { x: 0.0, y: 0.0, z: 0.0 },
        bounds_max: FfiVec3 { x: 0.0, y: 0.0, z: 0.0 },
    }
}

#[test]
fn get_stats_populates_struct() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        let mut stats = unwritten_stats();
        let ok = acacia_nav3d_get_stats(0, Out::from(&mut stats));
        assert_eq!(ok, 1);
        assert_eq!(stats.polygon_count, 1);
        assert_eq!(stats.vertex_count, 3);
    })
    .expect("no world is bound");
}

#[test]
fn get_stats_unknown_agent_returns_zero() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        let mut stats = unwritten_stats();
        let ok = acacia_nav3d_get_stats(99, Out::from(&mut stats));
        assert_eq!(ok, 0);
        assert_eq!(stats.vertex_count, 99);
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_null_buffer_reports_the_count() {
    let mut world = world_with_nav(7);
    enter_world(&mut world, |_| {
        for capacity in [0, 4] {
            // SAFETY: a null buffer is a size query and is never written.
            let (status, required) =
                out_value(|out| unsafe { acacia_nav3d_loaded_agent_types(std::ptr::null_mut(), capacity, out) });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(required, 1);
        }
    })
    .expect("no world is bound");
}

#[test]
fn ffi_nav_mesh_stats_3d_layout_matches_bindgen() {
    assert_eq!(std::mem::size_of::<FfiNavMeshStats3D>(), 48);
    assert_eq!(std::mem::align_of::<FfiNavMeshStats3D>(), 8);
}
