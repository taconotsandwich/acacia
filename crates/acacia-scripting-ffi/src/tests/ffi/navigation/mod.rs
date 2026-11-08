use std::time::{Duration, Instant};

use acacia_ecs::LocalTransform2D;
use acacia_ecs::world::World;
use acacia_navigation_core::area::AREA_WALKABLE;
use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};
use acacia_navigation_core::{NavBvh, NavigationWorld, PathHandle};
use acacia_navigation2d::NavMeshAgent2D;
use acacia_navigation3d::NavMeshAgent3D;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

mod buffers;

fn flat_grid_navmesh(width: usize, depth: usize) -> NavMesh3D {
    let cols = width + 1;
    let rows = depth + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let triangle_idx =
        |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

    let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(width * depth * 2);
    let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let mut t_a_n = [NavMeshPolygon::SENTINEL; 6];
            if r > 0 {
                t_a_n[0] = triangle_idx(c, r - 1, 1);
            }
            t_a_n[1] = triangle_idx(c, r, 1);
            if c > 0 {
                t_a_n[2] = triangle_idx(c - 1, r, 1);
            }
            polys.push(make_triangle(
                [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                [t_a_n[0], t_a_n[1], t_a_n[2]],
                AREA_WALKABLE,
            ));
            area_ids.push(AREA_WALKABLE);

            let mut t_b_n = [NavMeshPolygon::SENTINEL; 6];
            if c + 1 < width {
                t_b_n[0] = triangle_idx(c + 1, r, 0);
            }
            if r + 1 < depth {
                t_b_n[1] = triangle_idx(c, r + 1, 0);
            }
            t_b_n[2] = triangle_idx(c, r, 0);
            polys.push(make_triangle(
                [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                [t_b_n[0], t_b_n[1], t_b_n[2]],
                AREA_WALKABLE,
            ));
            area_ids.push(AREA_WALKABLE);
        }
    }

    let mut mesh = NavMesh3D::new(0);
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon {
    let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [NavMeshPolygon::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area,
    }
}

fn setup_world_with_navmesh() -> World {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    let mut nav = NavigationWorld::new();
    nav.load_navmesh(0, flat_grid_navmesh(10, 10));
    world.insert_resource(nav);
    world
}

fn ffi_vec3(x: f32, y: f32, z: f32) -> FfiVec3 {
    FfiVec3 { x, y, z }
}

fn ffi_vec2(x: f32, y: f32) -> FfiVec2 {
    FfiVec2 { x, y }
}

#[test]
fn handle_registry_allocates_nonzero() {
    let mut reg = HandleRegistry::new();
    let id = reg.insert(PathHandle::ready_empty());
    assert_ne!(id, 0);
    assert!(matches!(
        reg.entries.get(&id),
        Some(HandleState::Pending(_))
    ));
}

#[test]
fn handle_registry_destroy_removes_entry() {
    let mut reg = HandleRegistry::new();
    let id = reg.insert(PathHandle::ready_empty());
    assert!(reg.entries.contains_key(&id));
    reg.entries.remove(&id);
    assert!(!reg.entries.contains_key(&id));
}

#[test]
fn ffi_find_path_writes_waypoints() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 32];
        let mut count = MaybeUninit::<u32>::uninit();
        let mut is_complete = MaybeUninit::<u8>::uninit();
        let mut total_length = MaybeUninit::<f32>::uninit();
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.5, 0.0, 0.5),
                ffi_vec3(8.5, 0.0, 8.5),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Some(&mut count),
                Some(&mut is_complete),
                Some(&mut total_length),
            )
        };
        assert!(
            written >= 2,
            "expected at least two waypoints, got {}",
            written
        );
        // SAFETY: the export found a path, so it wrote every present out.
        let (count, is_complete, total_length) = unsafe {
            (
                count.assume_init(),
                is_complete.assume_init(),
                total_length.assume_init(),
            )
        };
        assert_eq!(count, written as u32);
        assert_ne!(is_complete, 0);
        assert!(total_length > 0.0);
        for wp in &waypoints[..written as usize] {
            assert!(wp.y.abs() < 1e-4, "waypoint off plane: {wp:?}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn ffi_find_path_with_small_buffer_returns_truncation_code() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 1];
        let mut count = MaybeUninit::<u32>::uninit();
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.5, 0.0, 0.5),
                ffi_vec3(8.5, 0.0, 8.5),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Some(&mut count),
                None,
                None,
            )
        };
        assert_eq!(written, TRUNCATED);
        // SAFETY: a truncated path still writes the full count.
        let count = unsafe { count.assume_init() };
        assert!(
            count >= 2,
            "expected total waypoint count >= 2, got {}",
            count
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_find_path_no_world_returns_error() {
    let mut count = MaybeUninit::<u32>::uninit();
    // SAFETY: a null buffer with capacity 0 is an empty buffer.
    let written = unsafe {
        acacia_nav_find_path(
            ffi_vec3(0.0, 0.0, 0.0),
            ffi_vec3(1.0, 0.0, 1.0),
            0,
            std::ptr::null_mut(),
            0,
            Some(&mut count),
            None,
            None,
        )
    };
    assert_eq!(written, ERROR_NO_WORLD);
}

#[test]
fn ffi_find_path_async_handle_resolves() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let handle =
            acacia_nav_find_path_async(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
        assert_ne!(handle, 0);

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if acacia_nav_path_handle_is_complete(handle) {
                break;
            }
            if Instant::now() >= deadline {
                acacia_nav_path_handle_destroy(handle);
                panic!("async handle did not resolve in 5s");
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 32];
        let mut count = MaybeUninit::<u32>::uninit();
        let mut is_complete = MaybeUninit::<u8>::uninit();
        let mut total_length = MaybeUninit::<f32>::uninit();
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav_path_handle_try_take(
                handle,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Some(&mut count),
                Some(&mut is_complete),
                Some(&mut total_length),
            )
        };
        assert!(
            written >= 2,
            "expected at least two waypoints from async, got {}",
            written
        );
        // SAFETY: the handle held a path, so the export wrote every present out.
        let (count, is_complete, total_length) = unsafe {
            (
                count.assume_init(),
                is_complete.assume_init(),
                total_length.assume_init(),
            )
        };
        assert_eq!(count, written as u32);
        assert_ne!(is_complete, 0);
        assert!(total_length > 0.0);

        // Subsequent try_take on a completed handle is idempotent: it returns
        // the same data with TRUNCATED for a zero-capacity probe.
        let mut probe_count = MaybeUninit::<u32>::uninit();
        // SAFETY: a null buffer with capacity 0 is an empty buffer.
        let probe = unsafe {
            acacia_nav_path_handle_try_take(
                handle,
                std::ptr::null_mut(),
                0,
                Some(&mut probe_count),
                None,
                None,
            )
        };
        // probe.= TRUNCATED if count > capacity (which it is: count > 0, cap=0)
        assert_eq!(probe, TRUNCATED);
        // SAFETY: a truncated path still writes the full count.
        assert_eq!(unsafe { probe_count.assume_init() } as i32, written);

        acacia_nav_path_handle_destroy(handle);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_path_handle_invalid_id_returns_error() {
    assert!(!acacia_nav_path_handle_is_complete(0));
    // SAFETY: a null buffer with capacity 0 is an empty buffer.
    let r =
        unsafe { acacia_nav_path_handle_try_take(0, std::ptr::null_mut(), 0, None, None, None) };
    assert_eq!(r, ERROR_INVALID_HANDLE);
    // Destroy on unknown id is a no-op.
    acacia_nav_path_handle_destroy(99_999_999);
}

#[test]
fn ffi_sample_position_returns_hit() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let mut hit = MaybeUninit::<FfiNavMeshHit>::uninit();
        let ok = acacia_nav_sample_position(ffi_vec3(2.0, 0.5, 2.0), 2.0, 0, Some(&mut hit));
        assert_eq!(ok, FFI_TRUE);
        // SAFETY: the export returned true, so it wrote the slot.
        let hit = unsafe { hit.assume_init() };
        assert!(hit.position.y.abs() < 1e-3);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_sample_position_null_returns_false() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let ok = acacia_nav_sample_position(ffi_vec3(0.0, 0.0, 0.0), 2.0, 0, None);
        assert_eq!(ok, FFI_ERROR);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_set_get_area_cost_roundtrips() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let status = acacia_nav_set_area_cost(0, 3, 0.5);
        assert_eq!(status, StatusCode::Ok);
        let cost = acacia_nav_get_area_cost(0, 3);
        assert!((cost - 0.5).abs() < 1e-5, "got cost {cost}");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_is_reachable_within_navmesh_returns_true() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let reachable =
            acacia_nav_is_reachable(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
        assert_eq!(reachable, FFI_TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_set_destination_updates_state() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent3D::default());
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        let changed = acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(3.0, 0.0, 4.0));
        assert_eq!(changed, FFI_TRUE);
        assert_eq!(acacia_nav_agent_path_pending(ffi_entity), FFI_TRUE);

        let mut dest = MaybeUninit::<FfiVec3>::uninit();
        let has_dest = acacia_nav_agent_get_destination(ffi_entity, Some(&mut dest));
        assert_eq!(has_dest, FFI_TRUE);
        // SAFETY: the export returned true, so it wrote the slot.
        let dest = unsafe { dest.assume_init() };
        assert!((dest.x - 3.0).abs() < 1e-5);
        assert!((dest.z - 4.0).abs() < 1e-5);

        let reset = acacia_nav_agent_reset_path(ffi_entity);
        assert_eq!(reset, StatusCode::Ok);
        assert_eq!(acacia_nav_agent_path_pending(ffi_entity), FFI_FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent2d_destination_and_move_update_2d_state() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent2D::default());
    world.add_component(entity, LocalTransform2D::default());
    enter_world(&mut world, |scope| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        let changed = acacia_nav_agent2d_set_destination(ffi_entity, ffi_vec2(3.0, 4.0));
        assert_eq!(changed, FFI_TRUE);
        assert_eq!(acacia_nav_agent2d_path_pending(ffi_entity), FFI_TRUE);

        let mut dest = MaybeUninit::<FfiVec2>::uninit();
        let has_dest = acacia_nav_agent2d_get_destination(ffi_entity, Some(&mut dest));
        assert_eq!(has_dest, FFI_TRUE);
        // SAFETY: the export returned true, so it wrote the slot.
        let dest = unsafe { dest.assume_init() };
        assert!((dest.x - 3.0).abs() < 1e-5);
        assert!((dest.y - 4.0).abs() < 1e-5);

        let moved = acacia_nav_agent2d_move(ffi_entity, ffi_vec2(1.0, -2.0));
        assert_eq!(moved, StatusCode::Ok);
        scope.with_mut(|world| {
            let local = world.get_component::<LocalTransform2D>(entity).unwrap();
            assert_eq!(local.position, Vec2::new(1.0, -2.0));
        });

        let reset = acacia_nav_agent2d_reset_path(ffi_entity);
        assert_eq!(reset, StatusCode::Ok);
        assert_eq!(acacia_nav_agent2d_path_pending(ffi_entity), FFI_FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_warp_clears_destination() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent3D::default());
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(3.0, 0.0, 4.0));
        let status = acacia_nav_agent_warp(ffi_entity, ffi_vec3(10.0, 0.0, 10.0));
        assert_eq!(status, StatusCode::Ok);
        let mut dest = MaybeUninit::<FfiVec3>::uninit();
        let has_dest = acacia_nav_agent_get_destination(ffi_entity, Some(&mut dest));
        assert_eq!(has_dest, FFI_FALSE, "warp should clear destination");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_no_component_returns_false_or_error() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    // Spawn an entity but do NOT attach a NavMeshAgent3D component to it.
    let entity = world.spawn();
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        let changed = acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(0.0, 0.0, 0.0));
        assert_eq!(changed, FFI_ERROR);
        let status = acacia_nav_agent_reset_path(ffi_entity);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_nav_agent_has_path(ffi_entity), FFI_ERROR);
        assert_eq!(acacia_nav_agent_has_reached(ffi_entity), FFI_ERROR);
        assert_eq!(acacia_nav_agent_is_on_off_mesh_link(ffi_entity), FFI_ERROR);

        // Silence the unused import warning when we don't use acacia_entity_create.
        let _ = acacia_entity_create;
    })
    .expect("no world is bound");
}

#[test]
fn ffi_layout_size_align() {
    // FfiNavMeshHit = 2*Vec3(12) + f32(4) + u32(4) + u32(4) = 36, align 4
    assert_eq!(std::mem::size_of::<FfiNavMeshHit>(), 36);
    assert_eq!(std::mem::align_of::<FfiNavMeshHit>(), 4);
}

#[test]
fn ffi_bake_settings_layout() {
    // Must match the bindgen-generated struct on the C# side, 40 bytes
    // total with explicit padding bytes so the layout is identical
    // across alignment boundaries.
    assert_eq!(std::mem::size_of::<FfiNavMeshBakeSettings>(), 40);
    assert_eq!(std::mem::align_of::<FfiNavMeshBakeSettings>(), 4);
}

#[test]
fn ffi_off_mesh_link_data_layout() {
    // 2*Vec3(12) + 4 padding bytes + f32(4) + u32(4) = 36, align 4
    assert_eq!(std::mem::size_of::<FfiOffMeshLinkData>(), 36);
    assert_eq!(std::mem::align_of::<FfiOffMeshLinkData>(), 4);
}

fn world_with_agent_at(position: Vec3) -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent3D::default());
    world.add_component(
        entity,
        acacia_ecs::LocalTransform3D {
            position,
            rotation: glam::Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    (world, entity)
}

#[test]
fn ffi_agent_move_offsets_local_transform_relative() {
    let (mut world, entity) = world_with_agent_at(Vec3::new(5.0, 0.0, 7.0));
    // Set a destination so we can verify Move() does NOT clear it.
    {
        let agent = world.get_component_mut::<NavMeshAgent3D>(entity).unwrap();
        agent.set_destination(Vec3::new(10.0, 0.0, 10.0));
    }
    enter_world(&mut world, |scope| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let transform = world
                .get_component::<acacia_ecs::LocalTransform3D>(entity)
                .expect("entity has LocalTransform3D");
            assert!((transform.position.x - 6.0).abs() < 1e-5);
            assert!((transform.position.z - 7.0).abs() < 1e-5);
        });
        scope.with_mut(|world| {
            let agent = world.get_component::<NavMeshAgent3D>(entity).unwrap();
            assert_eq!(
                agent.destination(),
                Some(Vec3::new(10.0, 0.0, 10.0)),
                "Move() must not clear the destination"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_get_desired_velocity_initial_is_zero() {
    let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let mut v = MaybeUninit::<FfiVec3>::uninit();
        let ok = acacia_nav_agent_get_desired_velocity(ffi_entity, Some(&mut v));
        assert_eq!(ok, FFI_TRUE);
        // SAFETY: the export returned true, so it wrote the slot.
        let v = unsafe { v.assume_init() };
        assert!(v.x.abs() < 1e-5 && v.y.abs() < 1e-5 && v.z.abs() < 1e-5);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_current_off_mesh_link_when_absent_returns_false() {
    let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let mut data = MaybeUninit::<FfiOffMeshLinkData>::uninit();
        let ok = acacia_nav_agent_get_current_off_mesh_link(ffi_entity, Some(&mut data));
        assert_eq!(
            ok, FFI_FALSE,
            "agent without an active link should return false"
        );

        // SAFETY: a null buffer with capacity 0 is an empty buffer.
        let tag_written = unsafe {
            acacia_nav_agent_get_current_off_mesh_link_tag(ffi_entity, std::ptr::null_mut(), 0)
        };
        assert_eq!(tag_written, 0, "no active link => zero tag bytes");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_move_on_dead_entity_returns_entity_dead() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.despawn(entity);
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_agent_move_without_navmesh_agent_returns_component_not_found() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    let entity = world.spawn();
    // No NavMeshAgent3D attached.
    enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_bake_tiled_count_invalid_handle_returns_minus_one() {
    assert_eq!(acacia_nav_bake_tiled_count(0), -1);
    assert_eq!(acacia_nav_bake_tiled_count(u64::MAX), -1);
}

#[test]
fn ffi_bake_tiled_destroy_invalid_handle_is_safe() {
    assert!(!acacia_nav_bake_tiled_destroy(0));
    assert!(!acacia_nav_bake_tiled_destroy(u64::MAX));
}
