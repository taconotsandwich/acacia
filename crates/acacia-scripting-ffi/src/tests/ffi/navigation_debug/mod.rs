use std::mem::MaybeUninit;

use acacia_ecs::World;
use acacia_navigation_core::area::AREA_WALKABLE;
use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};
use acacia_navigation_core::{
    NavBvh, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags, NavigationWorld,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::Vec3;

use super::*;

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
        let mut out = MaybeUninit::<u32>::uninit();
        let status = acacia_nav_debug_get_flags(Some(&mut out));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { out.assume_init() }, bits);
    })
    .expect("no world is bound");
}

#[test]
fn set_get_overlay_alpha_clamps_to_unit_range() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_debug_set_overlay_alpha(2.0), StatusCode::Ok);
        let mut alpha = MaybeUninit::<f32>::uninit();
        let status = acacia_nav_debug_get_overlay_alpha(Some(&mut alpha));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert!((unsafe { alpha.assume_init() } - 1.0).abs() < 1e-5);

        assert_eq!(acacia_nav_debug_set_overlay_alpha(-1.0), StatusCode::Ok);
        let status = acacia_nav_debug_get_overlay_alpha(Some(&mut alpha));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert!((unsafe { alpha.assume_init() } - 0.0).abs() < 1e-5);
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_returns_count_and_writes_buffer() {
    let mut world = world_with_nav(7);
    enter_world(&mut world, |_| {
        let mut buf = [0u32; 4];
        // SAFETY: `buf` holds 4 writable `u32` slots.
        let written = unsafe { acacia_nav_debug_loaded_agent_types(buf.as_mut_ptr(), 4) };
        assert_eq!(written, 1);
        assert_eq!(buf[0], 7);
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_truncated_returns_negative_count() {
    let mut world = world_with_nav(7);
    let nav = world.resource_mut::<NavigationWorld>();
    nav.load_navmesh(8, simple_navmesh());
    nav.load_navmesh(9, simple_navmesh());
    enter_world(&mut world, |_| {
        let mut buf = [0u32; 1];
        // SAFETY: `buf` holds 1 writable `u32` slot.
        let written = unsafe { acacia_nav_debug_loaded_agent_types(buf.as_mut_ptr(), 1) };
        assert_eq!(written, -3, "negative count signals truncation");
    })
    .expect("no world is bound");
}

#[test]
fn get_stats_populates_struct() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        let mut stats = MaybeUninit::<FfiNavMeshStats>::uninit();
        let ok = acacia_nav_debug_get_stats(0, Some(&mut stats));
        assert_eq!(ok, 1);
        // SAFETY: the export returned 1, so it wrote the slot.
        let stats = unsafe { stats.assume_init() };
        assert_eq!(stats.polygon_count, 1);
        assert_eq!(stats.vertex_count, 3);
    })
    .expect("no world is bound");
}

#[test]
fn get_stats_unknown_agent_returns_zero() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        let mut stats = MaybeUninit::new(FfiNavMeshStats {
            estimated_bytes: 0,
            vertex_count: 99,
            polygon_count: 0,
            off_mesh_link_count: 0,
            _padding: 0,
            bounds_min: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            bounds_max: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        });
        let ok = acacia_nav_debug_get_stats(99, Some(&mut stats));
        assert_eq!(ok, 0);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { stats.assume_init() }.vertex_count, 99);
    })
    .expect("no world is bound");
}

#[test]
fn get_flags_null_out_reports_the_argument() {
    let mut world = world_with_nav(0);
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_nav_debug_get_flags(None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_flags: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn loaded_agent_types_null_buffer_reports_the_count() {
    let mut world = world_with_nav(7);
    enter_world(&mut world, |_| {
        // SAFETY: a null buffer is a size query and is never written.
        let written = unsafe { acacia_nav_debug_loaded_agent_types(std::ptr::null_mut(), 4) };
        assert_eq!(written, 1);
        // SAFETY: as above.
        let short = unsafe { acacia_nav_debug_loaded_agent_types(std::ptr::null_mut(), 0) };
        assert_eq!(
            short, -1,
            "a capacity below the count still signals truncation"
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_nav_mesh_stats_layout_matches_bindgen() {
    assert_eq!(std::mem::size_of::<FfiNavMeshStats>(), 48);
    assert_eq!(std::mem::align_of::<FfiNavMeshStats>(), 8);
}
