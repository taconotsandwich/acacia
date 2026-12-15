use super::*;

use acacia_scripting_core::script_commands::{clear_commands, enter_deferred, exit_deferred, flush_core_commands};

#[test]
fn add_force_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_add_force(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "force: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_add_impulse(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_torque_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_add_torque(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_torque_impulse_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_add_torque_impulse(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_at_point_null_force_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let point = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        let status = acacia_rigidbody3d_add_force_at_point(entity, None, Some(&point));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_at_point_null_point_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let force = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
        let status = acacia_rigidbody3d_add_force_at_point(entity, Some(&force), None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_at_point_null_impulse_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let point = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        let status = acacia_rigidbody3d_add_impulse_at_point(entity, None, Some(&point));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_at_point_null_point_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let impulse = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
        let status = acacia_rigidbody3d_add_impulse_at_point(entity, Some(&impulse), None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_at_point_non_finite_force_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let nan_force = FfiVec3 {
        x: f32::NAN,
        y: 0.0,
        z: 0.0,
    };
    let point = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    assert_eq!(
        acacia_rigidbody3d_add_force_at_point(entity, Some(&nan_force), Some(&point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn add_force_at_point_non_finite_point_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let force = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
    let nan_point = FfiVec3 {
        x: f32::INFINITY,
        y: 0.0,
        z: 0.0,
    };
    assert_eq!(
        acacia_rigidbody3d_add_force_at_point(entity, Some(&force), Some(&nan_point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn add_impulse_at_point_non_finite_impulse_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let nan_impulse = FfiVec3 {
        x: 0.0,
        y: f32::NAN,
        z: 0.0,
    };
    let point = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    assert_eq!(
        acacia_rigidbody3d_add_impulse_at_point(entity, Some(&nan_impulse), Some(&point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn add_impulse_at_point_non_finite_point_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let impulse = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
    let nan_point = FfiVec3 {
        x: 0.0,
        y: f32::NAN,
        z: 0.0,
    };
    assert_eq!(
        acacia_rigidbody3d_add_impulse_at_point(entity, Some(&impulse), Some(&nan_point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn add_force_at_point_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let force = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
        let point = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(
            acacia_rigidbody3d_add_force_at_point(entity, Some(&force), Some(&point)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_at_point_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let impulse = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
        let point = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(
            acacia_rigidbody3d_add_impulse_at_point(entity, Some(&impulse), Some(&point)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn add_force_at_point_immediate_writes_to_buffer() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let force = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        let point = FfiVec3 { x: 4.0, y: 5.0, z: 6.0 };
        let status = acacia_rigidbody3d_add_force_at_point(entity, Some(&force), Some(&point));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let buf = world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap();
            assert_eq!(buf.len(), 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_at_point_immediate_writes_to_buffer() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let impulse = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        let point = FfiVec3 { x: 4.0, y: 5.0, z: 6.0 };
        let status = acacia_rigidbody3d_add_impulse_at_point(entity, Some(&impulse), Some(&point));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let buf = world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap();
            assert_eq!(buf.len(), 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn deferred_add_force_at_point_enqueues_command() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |scope| {
        exit_deferred();
        clear_commands();

        let entity = acacia_entity_create();
        let force = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        let point = FfiVec3 { x: 4.0, y: 5.0, z: 6.0 };

        enter_deferred();
        let status = acacia_rigidbody3d_add_force_at_point(entity, Some(&force), Some(&point));
        assert_eq!(status, StatusCode::Ok);
        exit_deferred();

        // Nothing in the buffer yet.
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap().len(),
                0
            );
        });

        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap().len(),
                1
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn deferred_add_impulse_at_point_enqueues_command() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |scope| {
        exit_deferred();
        clear_commands();

        let entity = acacia_entity_create();
        let impulse = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        let point = FfiVec3 { x: 4.0, y: 5.0, z: 6.0 };

        enter_deferred();
        let status = acacia_rigidbody3d_add_impulse_at_point(entity, Some(&impulse), Some(&point));
        assert_eq!(status, StatusCode::Ok);
        exit_deferred();

        // Nothing in the buffer yet.
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap().len(),
                0
            );
        });

        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap().len(),
                1
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn get_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_get_linear_velocity(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn set_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_set_linear_velocity(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn get_angular_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_get_angular_velocity(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_angular_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_set_angular_velocity(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let force = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        let status = acacia_rigidbody3d_add_force(entity, Some(&force));
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn get_velocity_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = written(ZERO, |out| acacia_rigidbody3d_get_linear_velocity(entity, out));
        assert_eq!(status, Err(StatusCode::EntityDead));
    })
    .expect("no world is bound");
}

#[test]
fn set_velocity_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let vel = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        let status = acacia_rigidbody3d_set_linear_velocity(entity, Some(&vel));
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_no_world_returns_internal_error() {
    let force = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
    let status = acacia_rigidbody3d_add_force(FfiEntity(1), Some(&force));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_velocity_no_world_returns_internal_error() {
    let status = written(ZERO, |out| acacia_rigidbody3d_get_linear_velocity(FfiEntity(1), out));
    assert_eq!(status, Err(StatusCode::InternalError));
}

#[test]
fn deferred_add_force_and_torque_skip_dead_entities_on_flush() {
    let mut world = setup_world();
    world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
    enter_world(&mut world, |scope| {
        exit_deferred();
        clear_commands();

        let alive = acacia_entity_create();
        let dead = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(dead);

        let vec = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
        enter_deferred();
        assert_eq!(acacia_rigidbody3d_add_force(dead, Some(&vec)), StatusCode::Ok);
        assert_eq!(acacia_rigidbody3d_add_force(alive, Some(&vec)), StatusCode::Ok);
        assert_eq!(acacia_rigidbody3d_add_torque(dead, Some(&vec)), StatusCode::Ok);
        assert_eq!(acacia_rigidbody3d_add_torque(alive, Some(&vec)), StatusCode::Ok);
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<acacia_physics3d::ForceBuffer3D>().unwrap().len(),
                0
            );
        });

        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            let entries = world
                .get_resource_mut::<acacia_physics3d::ForceBuffer3D>()
                .unwrap()
                .drain();
            assert_eq!(entries.len(), 2);
            assert!(matches!(
                entries[0],
                acacia_physics3d::ForceEntry3D::Force { entity, .. } if entity == acacia_core::Entity::from(alive)
            ));
            assert!(matches!(
                entries[1],
                acacia_physics3d::ForceEntry3D::Torque { entity, .. } if entity == acacia_core::Entity::from(alive)
            ));
        });
    })
    .expect("no world is bound");
}
