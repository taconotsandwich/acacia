use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

fn ffi_entity_of(entity: Entity) -> FfiEntity {
    FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64)
}

#[test]
fn agent_getters_with_null_out_report_the_argument() {
    let mut world = World::new();
    world.register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    let entity = world.spawn();
    world.add_component(entity, NavMeshAgent3D::default());
    world.add_component(entity, NavMeshAgent2D::default());
    enter_world(&mut world, |_| {
        let ffi_entity = ffi_entity_of(entity);

        assert_eq!(
            acacia_nav_agent_get_velocity(ffi_entity, Out::null()),
            FFI_ERROR
        );
        assert_eq!(peek_last_error(), "out: null pointer");

        assert_eq!(
            acacia_nav_agent2d_get_velocity(ffi_entity, Out::null()),
            FFI_ERROR
        );
        assert_eq!(peek_last_error(), "out: null pointer");

        assert_eq!(
            acacia_nav_agent_get_current_off_mesh_link(ffi_entity, Out::null()),
            FFI_ERROR
        );
        assert_eq!(peek_last_error(), "out_data: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn sample_position_with_null_hit_reports_the_argument() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let ok = acacia_nav_sample_position(ffi_vec3(2.0, 0.5, 2.0), 2.0, 0, Out::null());
        assert_eq!(ok, FFI_ERROR);
        assert_eq!(peek_last_error(), "out_hit: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn find_path_with_null_waypoints_still_measures_against_the_capacity() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let find = |capacity: u32, count: &mut u32| {
            // SAFETY: a null buffer is a size query and is never written.
            unsafe {
                acacia_nav_find_path(
                    ffi_vec3(0.5, 0.0, 0.5),
                    ffi_vec3(8.5, 0.0, 8.5),
                    0,
                    std::ptr::null_mut(),
                    capacity,
                    Out::from(count),
                    Out::null(),
                    Out::null(),
                )
            }
        };
        let mut count = 0_u32;
        let written = find(64, &mut count);
        assert!(count >= 2, "expected at least 2 waypoints, got {count}");
        assert_eq!(written, count as i32);

        let mut short_count = 0_u32;
        assert_eq!(find(1, &mut short_count), TRUNCATED);
        assert_eq!(short_count, count);
    })
    .expect("no world is bound");
}
