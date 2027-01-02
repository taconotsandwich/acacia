use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::mem::offset_of;
mod builder;
mod components;
mod navigation_debug;
use std::time::{Duration, Instant};

use super::*;
use acacia_core::Vector2;
use acacia_ecs::{Transform2D, World};
use acacia_ffi_abi::{Out, out_value};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation_ffi::status::{
    ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, ERROR_NO_WORLD, ERROR_PENDING, FFI_ERROR, FFI_FALSE, FFI_TRUE, TRUNCATED,
};
use acacia_navigation2d::{NavMesh2D, NavMeshAgent2D, NavigationWorld2D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::{read_component, write_component_or_report};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

const ORIGIN: FfiVec2 = FfiVec2 { x: 0.0, y: 0.0 };

fn ffi_vec2(x: f32, y: f32) -> FfiVec2 {
    FfiVec2 { x, y }
}

fn assert_near(actual: FfiVec2, x: f32, y: f32) {
    assert!(
        (actual.x - x).abs() < 1e-5 && (actual.y - y).abs() < 1e-5,
        "expected ({x}, {y}), got {actual:?}"
    );
}

/// A hit no query writes, so a test sees what the query filled in.
fn blank_hit() -> FfiNavMeshHit2D {
    FfiNavMeshHit2D {
        position: ffi_vec2(f32::NAN, f32::NAN),
        normal: ffi_vec2(f32::NAN, f32::NAN),
        distance: f32::NAN,
        polygon_index: 7,
        area: 7,
    }
}

/// A raycast hit no query writes, so a test sees what the query filled in.
fn blank_ray() -> FfiNavRaycastHit2D {
    FfiNavRaycastHit2D {
        point: ffi_vec2(f32::NAN, f32::NAN),
        normal: ffi_vec2(f32::NAN, f32::NAN),
        distance: f32::NAN,
        reason: 7,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// A world whose 2D navmesh for agent type 0 is the strip (0,0)..(10,2),
/// split into two squares of area 0 and 3.
fn strip_world() -> World {
    let left = vec![
        Vector2::ZERO,
        Vector2::new(5.0, 0.0),
        Vector2::new(5.0, 2.0),
        Vector2::new(0.0, 2.0),
    ];
    let right = vec![
        Vector2::new(5.0, 0.0),
        Vector2::new(10.0, 0.0),
        Vector2::new(10.0, 2.0),
        Vector2::new(5.0, 2.0),
    ];
    let nav_mesh =
        NavMesh2D::from_convex_polygons(NavAgentTypeId::new(0), &[(left.to_glam(), 0), (right.to_glam(), 3)])
            .expect("valid strip");
    let mut nav = acacia_navigation2d::engine::navigation_world_2d();
    acacia_navigation2d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), nav_mesh);
    let mut world = World::new();
    world.insert_resource(nav);
    world
}

#[test]
fn status_codes_keep_the_managed_contract() {
    assert_eq!(
        [
            TRUNCATED,
            ERROR_INVALID_ARG,
            ERROR_NO_WORLD,
            ERROR_INVALID_HANDLE,
            ERROR_PENDING
        ],
        [-1, -2, -3, -4, -5]
    );
    assert_eq!([FFI_FALSE, FFI_TRUE, FFI_ERROR], [0, 1, 255]);
}

#[test]
fn nav_mesh_hit_2d_has_the_bindgen_layout() {
    assert_eq!(size_of::<FfiNavMeshHit2D>(), 28);
    assert_eq!(align_of::<FfiNavMeshHit2D>(), 4);
    assert_eq!(
        [
            offset_of!(FfiNavMeshHit2D, position),
            offset_of!(FfiNavMeshHit2D, normal),
            offset_of!(FfiNavMeshHit2D, distance),
            offset_of!(FfiNavMeshHit2D, polygon_index),
            offset_of!(FfiNavMeshHit2D, area),
        ],
        [0, 8, 16, 20, 24]
    );
}

#[test]
fn find_path_runs_on_the_2d_world() {
    let mut world = strip_world();
    enter_world(&mut world, |_| {
        let mut waypoints = [ORIGIN; 8];
        let mut count = 0_u32;
        let mut is_complete = 0_u8;
        let mut total_length = 0.0_f32;
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav2d_find_path(
                ffi_vec2(1.0, 1.0),
                ffi_vec2(9.0, 1.0),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Out::from(&mut count),
                Out::from(&mut is_complete),
                Out::from(&mut total_length),
            )
        };
        assert!(written >= 2, "got {written}");
        assert_eq!(count, written as u32);
        assert_eq!(is_complete, FFI_TRUE);
        assert!((total_length - 8.0).abs() < 1e-4, "got {total_length}");
        assert_near(waypoints[written as usize - 1], 9.0, 1.0);

        // SAFETY: a null buffer with capacity 0 asks only for the counts.
        let (truncated, counted) = out_value(|out| unsafe {
            acacia_nav2d_find_path(
                ffi_vec2(1.0, 1.0),
                ffi_vec2(9.0, 1.0),
                0,
                std::ptr::null_mut(),
                0,
                out,
                Out::null(),
                Out::null(),
            )
        });
        assert_eq!(truncated, TRUNCATED);
        assert_eq!(counted, count);
    })
    .expect("world pointer set");
}

#[test]
fn queries_without_a_world_report_it() {
    // SAFETY: a null buffer with capacity 0 asks only for the counts.
    let (written, _) = out_value(|out| unsafe {
        acacia_nav2d_find_path(
            ORIGIN,
            ffi_vec2(1.0, 1.0),
            0,
            std::ptr::null_mut(),
            0,
            out,
            Out::null(),
            Out::null(),
        )
    });
    assert_eq!(written, ERROR_NO_WORLD);
    assert_eq!(acacia_nav2d_find_path_async(ORIGIN, ORIGIN, 0), 0);
    assert_eq!(acacia_nav2d_is_reachable(ORIGIN, ORIGIN, 0), FFI_ERROR);
    assert_eq!(peek_last_error(), "no world pointer set");
}

#[test]
fn async_path_handles_resolve_once_and_then_go_away() {
    let mut world = strip_world();
    enter_world(&mut world, |_| {
        let handle = acacia_nav2d_find_path_async(ffi_vec2(1.0, 1.0), ffi_vec2(9.0, 1.0), 0);
        assert_ne!(handle, 0);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !acacia_nav2d_path_handle_is_complete(handle) {
            assert!(Instant::now() < deadline, "the path did not resolve in 5s");
            std::thread::sleep(Duration::from_millis(5));
        }

        let mut waypoints = [ORIGIN; 8];
        let mut count = 0_u32;
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let take = |waypoints: &mut [FfiVec2], count: &mut u32| unsafe {
            acacia_nav2d_path_handle_try_take(
                handle,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Out::from(count),
                Out::null(),
                Out::null(),
            )
        };
        let written = take(&mut waypoints, &mut count);
        assert!(written >= 2, "got {written}");
        assert_eq!(
            take(&mut waypoints, &mut count),
            written,
            "a second take reads the same path"
        );

        acacia_nav2d_path_handle_destroy(handle);
        assert!(!acacia_nav2d_path_handle_is_complete(handle));
        assert_eq!(take(&mut waypoints, &mut count), ERROR_INVALID_HANDLE);
    })
    .expect("world pointer set");
    assert!(!acacia_nav2d_path_handle_is_complete(0));
}

#[test]
fn sample_raycast_and_reachability_read_the_2d_nav_mesh() {
    let mut world = strip_world();
    enter_world(&mut world, |_| {
        let mut hit = blank_hit();
        let found = acacia_nav2d_sample_position(ffi_vec2(7.0, 3.0), 2.0, 0, Out::from(&mut hit));
        assert_eq!(found, FFI_TRUE);
        assert_near(hit.position, 7.0, 2.0);
        assert_near(hit.normal, 0.0, 1.0);
        assert!((hit.distance - 1.0).abs() < 1e-5, "got {}", hit.distance);
        assert_eq!((hit.polygon_index, hit.area), (1, 3));

        let mut hit = blank_ray();
        let left = acacia_nav2d_raycast(ffi_vec2(1.0, 1.0), ffi_vec2(1.0, 5.0), 0, Out::from(&mut hit));
        assert_eq!(left, FFI_TRUE, "the ray leaves through the top edge");
        assert_near(hit.point, 1.0, 2.0);
        assert_near(hit.normal, 0.0, 1.0);
        assert_eq!((hit.distance, hit.reason), (1.0, 0));
        let off = acacia_nav2d_raycast(ffi_vec2(50.0, 1.0), ffi_vec2(60.0, 1.0), 0, Out::from(&mut hit));
        assert_eq!(
            (off, hit.distance, hit.reason),
            (FFI_TRUE, 0.0, 1),
            "the start is off the mesh"
        );
        let unbaked = acacia_nav2d_raycast(ffi_vec2(1.0, 1.0), ffi_vec2(9.0, 1.0), 9, Out::from(&mut hit));
        assert_eq!((unbaked, hit.reason), (FFI_TRUE, 2), "the agent type has no navmesh");
        let mut hit = blank_ray();
        let left = acacia_nav2d_raycast(ffi_vec2(1.0, 1.0), ffi_vec2(9.0, 1.0), 0, Out::from(&mut hit));
        assert_eq!(left, FFI_FALSE, "the ray reaches its end across both squares");
        assert!(
            hit.point.x.is_nan(),
            "a ray that stays on the mesh leaves the hit untouched"
        );

        assert_eq!(
            acacia_nav2d_is_reachable(ffi_vec2(1.0, 1.0), ffi_vec2(9.0, 1.0), 0),
            FFI_TRUE
        );
        assert_eq!(acacia_nav2d_sample_position(ORIGIN, 1.0, 0, Out::null()), FFI_ERROR);
        assert_eq!(peek_last_error(), "out_hit: null pointer");
    })
    .expect("world pointer set");
}

#[test]
fn destination_and_move_update_a_2d_agent() {
    let mut world = World::new();
    world.register_component::<acacia_navigation2d::NavMeshAgent2D>("NavMeshAgent2D");
    world.register_component::<Transform2D>("Transform2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation2d::NavMeshAgent2D::default());
    world.add_component(entity, Transform2D::default());
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_nav_agent2d_set_destination(entity, FfiVec2 { x: 3.0, y: 4.0 }),
            FFI_TRUE
        );
        let mut destination = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        assert_eq!(
            acacia_nav_agent2d_get_destination(entity, Out::from(&mut destination)),
            FFI_TRUE
        );
        assert_eq!((destination.x, destination.y), (3.0, 4.0));
        assert_eq!(
            acacia_nav_agent2d_move_by(entity, FfiVec2 { x: 1.0, y: -2.0 }),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let entity = acacia_core::Entity::from(entity);
            assert_eq!(
                world.get_component::<Transform2D>(entity).unwrap().local_position(),
                Vector2::new(1.0, -2.0)
            );
        });
        assert_eq!(acacia_nav_agent2d_reset_path(entity), StatusCode::Ok);
        assert_eq!(acacia_nav_agent2d_path_pending(entity), FFI_FALSE);
    })
    .expect("world pointer set");
}

#[test]
fn getter_with_null_out_reports_the_argument() {
    let mut world = World::new();
    world.register_component::<acacia_navigation2d::NavMeshAgent2D>("NavMeshAgent2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_navigation2d::NavMeshAgent2D::default());
    let entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    enter_world(&mut world, |_| {
        assert_eq!(acacia_nav_agent2d_get_velocity(entity, Out::null()), FFI_ERROR);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(acacia_nav_agent2d_get_path_generation(entity, Out::null()), FFI_ERROR);
        assert_eq!(peek_last_error(), "out: null pointer");
        let mut generation = u32::MAX;
        assert_eq!(
            acacia_nav_agent2d_get_path_generation(entity, Out::from(&mut generation)),
            FFI_TRUE
        );
        assert_eq!(generation, 0);
    })
    .expect("world pointer set");
}

#[test]
fn scripting_access_mutates_navigation_agent_2d() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent2D::default());
    enter_world(&mut world, |_| {
        let target = Vector2::new(3.0, 4.0);
        write_component_or_report::<NavMeshAgent2D, _>(entity, "entity has no NavMeshAgent2D", |agent| {
            agent.set_destination(target).unwrap()
        })
        .expect("the scripting bridge can mutate the moved component");

        assert_eq!(
            read_component::<NavMeshAgent2D, _>(entity, NavMeshAgent2D::destination).unwrap(),
            Some(target)
        );
    })
    .expect("no world is bound");
}
