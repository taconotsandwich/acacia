use super::*;

use acacia_scripting_core::script_commands::{
    clear_commands, enter_deferred, exit_deferred, flush_core_commands,
};

#[test]
fn add_force_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_force(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_impulse(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_torque_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_torque(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_torque_impulse_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_torque_impulse(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_at_point_null_force_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, std::ptr::null(), &point) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_at_point_null_point_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_at_point_null_impulse_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, std::ptr::null(), &point) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_impulse_at_point_null_point_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let impulse = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, std::ptr::null()) };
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
    let point = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    assert_eq!(
        unsafe { acacia_rigidbody3d_add_force_at_point(entity, &nan_force, &point) },
        StatusCode::InvalidArgument
    );
}

#[test]
fn add_force_at_point_non_finite_point_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let force = FfiVec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    let nan_point = FfiVec3 {
        x: f32::INFINITY,
        y: 0.0,
        z: 0.0,
    };
    assert_eq!(
        unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &nan_point) },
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
    let point = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    assert_eq!(
        unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &nan_impulse, &point) },
        StatusCode::InvalidArgument
    );
}

#[test]
fn add_impulse_at_point_non_finite_point_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let impulse = FfiVec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    let nan_point = FfiVec3 {
        x: 0.0,
        y: f32::NAN,
        z: 0.0,
    };
    assert_eq!(
        unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &nan_point) },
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

        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) },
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

        let impulse = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) },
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
        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) };
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let buf = world
                .get_resource::<acacia_physics3d::ForceBuffer3D>()
                .unwrap();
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
        let impulse = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) };
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let buf = world
                .get_resource::<acacia_physics3d::ForceBuffer3D>()
                .unwrap();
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
        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };

        enter_deferred();
        let status = unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) };
        assert_eq!(status, StatusCode::Ok);
        exit_deferred();

        // Nothing in the buffer yet.
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_resource::<acacia_physics3d::ForceBuffer3D>()
                    .unwrap()
                    .len(),
                0
            );
        });

        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_resource::<acacia_physics3d::ForceBuffer3D>()
                    .unwrap()
                    .len(),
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
        let impulse = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };

        enter_deferred();
        let status = unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) };
        assert_eq!(status, StatusCode::Ok);
        exit_deferred();

        // Nothing in the buffer yet.
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_resource::<acacia_physics3d::ForceBuffer3D>()
                    .unwrap()
                    .len(),
                0
            );
        });

        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_resource::<acacia_physics3d::ForceBuffer3D>()
                    .unwrap()
                    .len(),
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
        let status = unsafe { acacia_rigidbody3d_get_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set_velocity(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn get_angular_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status =
            unsafe { acacia_rigidbody3d_get_angular_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_angular_velocity_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set_angular_velocity(entity, std::ptr::null()) };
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

        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_force(entity, &force as *const FfiVec3) };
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

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_rigidbody3d_get_velocity(entity, &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn set_velocity_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let vel = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_rigidbody3d_set_velocity(entity, &vel as *const FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn add_force_no_world_returns_internal_error() {
    let force = FfiVec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    let status = unsafe { acacia_rigidbody3d_add_force(FfiEntity(1), &force as *const FfiVec3) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_velocity_no_world_returns_internal_error() {
    let mut out = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let status = unsafe { acacia_rigidbody3d_get_velocity(FfiEntity(1), &mut out as *mut FfiVec3) };
    assert_eq!(status, StatusCode::InternalError);
}
