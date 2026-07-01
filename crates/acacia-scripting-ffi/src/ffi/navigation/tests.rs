use std::time::{Duration, Instant};

use acacia_ecs::world::World;
use acacia_ecs::LocalTransform2D;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
use acacia_navigation::{NavBvh, NavMeshAgent, NavMeshAgent2D, NavigationWorld, PathHandle};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

use super::*;

fn flat_grid_navmesh(width: usize, depth: usize) -> NavMesh {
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

    let mut mesh = NavMesh::new(0);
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
    world.register_component::<NavMeshAgent>("NavMeshAgent");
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
    set_world_ptr(&mut world as *mut World);

    let mut waypoints = [FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }; 32];
    let mut count: u32 = 0;
    let mut is_complete: u8 = 0;
    let mut total_length: f32 = 0.0;
    let written = unsafe {
        acacia_nav_find_path(
            ffi_vec3(0.5, 0.0, 0.5),
            ffi_vec3(8.5, 0.0, 8.5),
            0,
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            &mut count as *mut u32,
            &mut is_complete as *mut u8,
            &mut total_length as *mut f32,
        )
    };
    assert!(
        written >= 2,
        "expected at least two waypoints, got {}",
        written
    );
    assert_eq!(count, written as u32);
    assert_ne!(is_complete, 0);
    assert!(total_length > 0.0);
    for wp in &waypoints[..written as usize] {
        assert!(wp.y.abs() < 1e-4, "waypoint off plane: {wp:?}");
    }

    clear_world_ptr();
}

#[test]
fn ffi_find_path_with_small_buffer_returns_truncation_code() {
    let mut world = setup_world_with_navmesh();
    set_world_ptr(&mut world as *mut World);

    let mut waypoints = [FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }; 1];
    let mut count: u32 = 0;
    let written = unsafe {
        acacia_nav_find_path(
            ffi_vec3(0.5, 0.0, 0.5),
            ffi_vec3(8.5, 0.0, 8.5),
            0,
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            &mut count as *mut u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(written, TRUNCATED);
    assert!(
        count >= 2,
        "expected total waypoint count >= 2, got {}",
        count
    );

    clear_world_ptr();
}

#[test]
fn ffi_find_path_no_world_returns_error() {
    clear_world_ptr();
    let mut count: u32 = 0;
    let written = unsafe {
        acacia_nav_find_path(
            ffi_vec3(0.0, 0.0, 0.0),
            ffi_vec3(1.0, 0.0, 1.0),
            0,
            std::ptr::null_mut(),
            0,
            &mut count as *mut u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(written, ERROR_NO_WORLD);
}

#[test]
fn ffi_find_path_async_handle_resolves() {
    let mut world = setup_world_with_navmesh();
    set_world_ptr(&mut world as *mut World);

    let handle = acacia_nav_find_path_async(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
    assert_ne!(handle, 0);

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if acacia_nav_path_handle_is_complete(handle) {
            break;
        }
        if Instant::now() >= deadline {
            acacia_nav_path_handle_destroy(handle);
            clear_world_ptr();
            panic!("async handle did not resolve in 5s");
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let mut waypoints = [FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }; 32];
    let mut count: u32 = 0;
    let mut is_complete: u8 = 0;
    let mut total_length: f32 = 0.0;
    let written = unsafe {
        acacia_nav_path_handle_try_take(
            handle,
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            &mut count as *mut u32,
            &mut is_complete as *mut u8,
            &mut total_length as *mut f32,
        )
    };
    assert!(
        written >= 2,
        "expected at least two waypoints from async, got {}",
        written
    );
    assert_eq!(count, written as u32);
    assert_ne!(is_complete, 0);
    assert!(total_length > 0.0);

    // Subsequent try_take on a completed handle is idempotent: it returns
    // the same data with TRUNCATED for a zero-capacity probe.
    let mut probe_count: u32 = 0;
    let probe = unsafe {
        acacia_nav_path_handle_try_take(
            handle,
            std::ptr::null_mut(),
            0,
            &mut probe_count as *mut u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    // probe.= TRUNCATED if count > capacity (which it is: count > 0, cap=0)
    assert_eq!(probe, TRUNCATED);
    assert_eq!(probe_count as i32, written);

    acacia_nav_path_handle_destroy(handle);
    clear_world_ptr();
}

#[test]
fn ffi_path_handle_invalid_id_returns_error() {
    clear_world_ptr();
    assert!(!acacia_nav_path_handle_is_complete(0));
    let r = unsafe {
        acacia_nav_path_handle_try_take(
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(r, ERROR_INVALID_HANDLE);
    // Destroy on unknown id is a no-op.
    acacia_nav_path_handle_destroy(99_999_999);
}

#[test]
fn ffi_sample_position_returns_hit() {
    let mut world = setup_world_with_navmesh();
    set_world_ptr(&mut world as *mut World);

    let mut hit = FfiNavMeshHit {
        position: ffi_vec3(0.0, 0.0, 0.0),
        normal: ffi_vec3(0.0, 0.0, 0.0),
        distance: 0.0,
        polygon_index: 0,
        area: 0,
    };
    let ok = unsafe {
        acacia_nav_sample_position(
            ffi_vec3(2.0, 0.5, 2.0),
            2.0,
            0,
            &mut hit as *mut FfiNavMeshHit,
        )
    };
    assert_eq!(ok, FFI_TRUE);
    assert!(hit.position.y.abs() < 1e-3);

    clear_world_ptr();
}

#[test]
fn ffi_sample_position_null_returns_false() {
    let mut world = setup_world_with_navmesh();
    set_world_ptr(&mut world as *mut World);

    let ok = unsafe {
        acacia_nav_sample_position(ffi_vec3(0.0, 0.0, 0.0), 2.0, 0, std::ptr::null_mut())
    };
    assert_eq!(ok, FFI_ERROR);

    clear_world_ptr();
}

#[test]
fn ffi_set_get_area_cost_roundtrips() {
    let mut world = setup_world_with_navmesh();
    set_world_ptr(&mut world as *mut World);

    let status = acacia_nav_set_area_cost(0, 3, 0.5);
    assert_eq!(status, StatusCode::Ok);
    let cost = acacia_nav_get_area_cost(0, 3);
    assert!((cost - 0.5).abs() < 1e-5, "got cost {cost}");

    clear_world_ptr();
}

#[test]
fn ffi_is_reachable_within_navmesh_returns_true() {
    let mut world = setup_world_with_navmesh();
    set_world_ptr(&mut world as *mut World);

    let reachable = acacia_nav_is_reachable(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
    assert_eq!(reachable, FFI_TRUE);

    clear_world_ptr();
}

#[test]
fn ffi_agent_set_destination_updates_state() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent>("NavMeshAgent");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent::default());
    set_world_ptr(&mut world as *mut World);

    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
    let changed = acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(3.0, 0.0, 4.0));
    assert_eq!(changed, FFI_TRUE);
    assert_eq!(acacia_nav_agent_path_pending(ffi_entity), FFI_TRUE);

    let mut dest = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let has_dest =
        unsafe { acacia_nav_agent_get_destination(ffi_entity, &mut dest as *mut FfiVec3) };
    assert_eq!(has_dest, FFI_TRUE);
    assert!((dest.x - 3.0).abs() < 1e-5);
    assert!((dest.z - 4.0).abs() < 1e-5);

    let reset = acacia_nav_agent_reset_path(ffi_entity);
    assert_eq!(reset, StatusCode::Ok);
    assert_eq!(acacia_nav_agent_path_pending(ffi_entity), FFI_FALSE);

    clear_world_ptr();
}

#[test]
fn ffi_agent2d_destination_and_move_update_2d_state() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent2D::default());
    world.add_component(entity, LocalTransform2D::default());
    set_world_ptr(&mut world as *mut World);

    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
    let changed = acacia_nav_agent2d_set_destination(ffi_entity, ffi_vec2(3.0, 4.0));
    assert_eq!(changed, FFI_TRUE);
    assert_eq!(acacia_nav_agent2d_path_pending(ffi_entity), FFI_TRUE);

    let mut dest = FfiVec2 { x: 0.0, y: 0.0 };
    let has_dest =
        unsafe { acacia_nav_agent2d_get_destination(ffi_entity, &mut dest as *mut FfiVec2) };
    assert_eq!(has_dest, FFI_TRUE);
    assert!((dest.x - 3.0).abs() < 1e-5);
    assert!((dest.y - 4.0).abs() < 1e-5);

    let moved = acacia_nav_agent2d_move(ffi_entity, ffi_vec2(1.0, -2.0));
    assert_eq!(moved, StatusCode::Ok);
    let local = world.get_component::<LocalTransform2D>(entity).unwrap();
    assert_eq!(local.position, Vec2::new(1.0, -2.0));

    let reset = acacia_nav_agent2d_reset_path(ffi_entity);
    assert_eq!(reset, StatusCode::Ok);
    assert_eq!(acacia_nav_agent2d_path_pending(ffi_entity), FFI_FALSE);

    clear_world_ptr();
}

#[test]
fn ffi_agent_warp_clears_destination() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent>("NavMeshAgent");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent::default());
    set_world_ptr(&mut world as *mut World);

    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
    acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(3.0, 0.0, 4.0));
    let status = acacia_nav_agent_warp(ffi_entity, ffi_vec3(10.0, 0.0, 10.0));
    assert_eq!(status, StatusCode::Ok);
    let mut dest = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let has_dest =
        unsafe { acacia_nav_agent_get_destination(ffi_entity, &mut dest as *mut FfiVec3) };
    assert_eq!(has_dest, FFI_FALSE, "warp should clear destination");

    clear_world_ptr();
}

#[test]
fn ffi_agent_no_component_returns_false_or_error() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent>("NavMeshAgent");
    // Spawn an entity but do NOT attach a NavMeshAgent component to it.
    let entity = world.spawn();
    set_world_ptr(&mut world as *mut World);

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

    clear_world_ptr();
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
    world.register_component::<NavMeshAgent>("NavMeshAgent");
    world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent::default());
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
        let agent = world.get_component_mut::<NavMeshAgent>(entity).unwrap();
        agent.set_destination(Vec3::new(10.0, 0.0, 10.0));
    }
    set_world_ptr(&mut world as *mut World);
    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
    assert_eq!(status, StatusCode::Ok);

    let transform = world
        .get_component::<acacia_ecs::LocalTransform3D>(entity)
        .expect("entity has LocalTransform3D");
    assert!((transform.position.x - 6.0).abs() < 1e-5);
    assert!((transform.position.z - 7.0).abs() < 1e-5);
    let agent = world.get_component::<NavMeshAgent>(entity).unwrap();
    assert_eq!(
        agent.destination(),
        Some(Vec3::new(10.0, 0.0, 10.0)),
        "Move() must not clear the destination"
    );

    clear_world_ptr();
}

#[test]
fn ffi_agent_get_desired_velocity_initial_is_zero() {
    let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
    set_world_ptr(&mut world as *mut World);
    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    let mut v = ffi_vec3(99.0, 99.0, 99.0);
    let ok = unsafe { acacia_nav_agent_get_desired_velocity(ffi_entity, &mut v as *mut FfiVec3) };
    assert_eq!(ok, FFI_TRUE);
    assert!(v.x.abs() < 1e-5 && v.y.abs() < 1e-5 && v.z.abs() < 1e-5);

    clear_world_ptr();
}

#[test]
fn ffi_agent_current_off_mesh_link_when_absent_returns_false() {
    let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
    set_world_ptr(&mut world as *mut World);
    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    let mut data = FfiOffMeshLinkData {
        start: ffi_vec3(0.0, 0.0, 0.0),
        end: ffi_vec3(0.0, 0.0, 0.0),
        bidirectional: 0,
        area: 0,
        _pad0: 0,
        _pad1: 0,
        width: 0.0,
        tag_len: 0,
    };
    let ok = unsafe {
        acacia_nav_agent_get_current_off_mesh_link(ffi_entity, &mut data as *mut FfiOffMeshLinkData)
    };
    assert_eq!(
        ok, FFI_FALSE,
        "agent without an active link should return false"
    );

    let tag_written = unsafe {
        acacia_nav_agent_get_current_off_mesh_link_tag(ffi_entity, std::ptr::null_mut(), 0)
    };
    assert_eq!(tag_written, 0, "no active link => zero tag bytes");

    clear_world_ptr();
}

#[test]
fn ffi_agent_move_on_dead_entity_returns_entity_dead() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent>("NavMeshAgent");
    world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.despawn(entity);
    set_world_ptr(&mut world as *mut World);
    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
fn ffi_agent_move_without_navmesh_agent_returns_component_not_found() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent>("NavMeshAgent");
    let entity = world.spawn();
    // No NavMeshAgent attached.
    set_world_ptr(&mut world as *mut World);
    let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

    let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
    assert_eq!(status, StatusCode::ComponentNotFound);

    clear_world_ptr();
}

fn default_ffi_bake_settings() -> FfiNavMeshBakeSettings {
    FfiNavMeshBakeSettings {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        two_sided_surfaces: 0,
        _pad3: 0,
        _pad4: 0,
        _pad5: 0,
    }
}

/// 64m x 64m flat quad with two triangles. Triangles are wound upward
/// (+Y), so the bake sees a walkable surface.
fn flat_quad_verts_indices() -> (Vec<FfiVec3>, Vec<u32>) {
    let s = 64.0;
    let verts = vec![
        FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        FfiVec3 {
            x: s,
            y: 0.0,
            z: 0.0,
        },
        FfiVec3 { x: s, y: 0.0, z: s },
        FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: s,
        },
    ];
    let indices: Vec<u32> = vec![0, 2, 1, 0, 3, 2];
    (verts, indices)
}

/// End-to-end exercise of the bake_tiled FFI iterator handle pattern:
/// bake -> count -> get_tile -> copy_bytes -> destroy.
#[test]
fn ffi_bake_tiled_iterator_handle_round_trip() {
    let (verts, indices) = flat_quad_verts_indices();
    let handle = unsafe {
        acacia_nav_bake_tiled(
            verts.as_ptr(),
            verts.len() as u32,
            indices.as_ptr(),
            indices.len() as u32,
            default_ffi_bake_settings(),
            32.0,
            0,
        )
    };
    assert_ne!(handle, 0, "bake_tiled must return a non-zero handle");

    let count = acacia_nav_bake_tiled_count(handle);
    assert_eq!(
        count, 4,
        "64m x 64m at 32m must produce a 2x2 grid of tiles"
    );

    // Iterate each tile: read coord + byte length, then copy bytes,
    // and round-trip through read_tile to confirm the bytes are valid
    // ATIL envelopes.
    for i in 0..count {
        let mut x = i32::MIN;
        let mut z = i32::MIN;
        let mut byte_len: u32 = 0;
        let ok = unsafe {
            acacia_nav_bake_tiled_get_tile(
                handle,
                i as u32,
                &mut x as *mut i32,
                &mut z as *mut i32,
                &mut byte_len as *mut u32,
            )
        };
        assert!(ok, "get_tile must succeed for valid index {}", i);
        assert!(byte_len > 0, "tile {} must have non-zero bytes", i);

        // Truncation check: zero-capacity buffer must return TRUNCATED.
        let trunc =
            unsafe { acacia_nav_bake_tiled_copy_bytes(handle, i as u32, std::ptr::null_mut(), 0) };
        assert_eq!(trunc, TRUNCATED, "zero-cap buffer must report truncation");

        let mut buf: Vec<u8> = vec![0; byte_len as usize];
        let written = unsafe {
            acacia_nav_bake_tiled_copy_bytes(handle, i as u32, buf.as_mut_ptr(), byte_len)
        };
        assert_eq!(
            written as u32, byte_len,
            "copy_bytes must write the full tile"
        );

        // Round-trip through read_tile.
        let tile =
            acacia_navigation::tiled::read_tile(&buf).expect("FFI-produced tile bytes must decode");
        assert_eq!(tile.coord().x, x);
        assert_eq!(tile.coord().z, z);
        assert!(tile.polygon_count() > 0);
    }

    // Out-of-range index must report failure.
    let bad = unsafe {
        acacia_nav_bake_tiled_get_tile(
            handle,
            count as u32 + 1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert!(!bad, "out-of-range index must return false");

    // Destroy the handle; second destroy is a no-op.
    assert!(acacia_nav_bake_tiled_destroy(handle));
    assert!(!acacia_nav_bake_tiled_destroy(handle));

    // Subsequent calls on the destroyed handle must report errors.
    assert_eq!(acacia_nav_bake_tiled_count(handle), -1);
}

#[test]
fn ffi_bake_tiled_rejects_empty_input() {
    let handle = unsafe {
        acacia_nav_bake_tiled(
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            default_ffi_bake_settings(),
            32.0,
            0,
        )
    };
    assert_eq!(handle, 0, "empty input must return 0 handle");
}

#[test]
fn ffi_bake_tiled_rejects_bad_tile_size() {
    let (verts, indices) = flat_quad_verts_indices();
    for bad_size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let h = unsafe {
            acacia_nav_bake_tiled(
                verts.as_ptr(),
                verts.len() as u32,
                indices.as_ptr(),
                indices.len() as u32,
                default_ffi_bake_settings(),
                bad_size,
                0,
            )
        };
        assert_eq!(h, 0, "tile_size {} must return 0", bad_size);
    }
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
