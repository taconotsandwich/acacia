use super::*;

#[test]
fn set_and_get_rigidbody_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let rb = FfiRigidbody3D {
            gravity_scale: 2.0,
            linear_damping: 0.5,
            angular_damping: 0.1,
            mass_override: 10.0,
            freeze_rotation: FfiBVec3 { x: 1, y: 0, z: 1 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType3D::KINEMATIC,
            ccd_enabled: 1,
            has_mass_override: 1,
        };

        let status = acacia_rigidbody3d_set(entity, Some(&rb));
        assert_eq!(status, StatusCode::Ok);

        let out = written(live_rigidbody(0.0), |out| {
            acacia_rigidbody3d_get(entity, out)
        })
        .expect("the body was just set");
        assert_eq!(out.gravity_scale, 2.0);
        assert_eq!(out.linear_damping, 0.5);
        assert_eq!(out.angular_damping, 0.1);
        assert_eq!(out.mass_override, 10.0);
        assert_eq!(out.freeze_rotation.x, 1);
        assert_eq!(out.freeze_rotation.y, 0);
        assert_eq!(out.freeze_rotation.z, 1);
        assert_eq!(out.body_type, FfiBodyType3D::KINEMATIC);
        assert_eq!(out.ccd_enabled, 1);
        assert_eq!(out.has_mass_override, 1);
    })
    .expect("no world is bound");
}

#[test]
fn rigidbody3d_set_rejects_invalid_ffi_values() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut rb = FfiRigidbody3D {
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType3D::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };

        rb.body_type = FfiBodyType3D(255);
        assert_eq!(
            acacia_rigidbody3d_set(entity, Some(&rb)),
            StatusCode::InvalidArgument
        );

        rb.body_type = FfiBodyType3D::DYNAMIC;
        rb.gravity_scale = f32::NAN;
        assert_eq!(
            acacia_rigidbody3d_set(entity, Some(&rb)),
            StatusCode::InvalidArgument
        );

        rb.gravity_scale = 1.0;
        rb.has_mass_override = 1;
        rb.mass_override = 0.0;
        assert_eq!(
            acacia_rigidbody3d_set(entity, Some(&rb)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn rigidbody3d_operations_reject_invalid_vectors_before_world_lookup() {
    let entity = FfiEntity(1);
    let invalid_vec = FfiVec3 {
        x: f32::NAN,
        y: 0.0,
        z: 0.0,
    };

    assert_eq!(
        acacia_rigidbody3d_add_force(entity, Some(&invalid_vec)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_rigidbody3d_set_velocity(entity, Some(&invalid_vec)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_rigidbody3d_move_position(entity, Some(&invalid_vec)),
        StatusCode::InvalidArgument
    );

    let zero_quat = FfiQuat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };
    assert_eq!(
        acacia_rigidbody3d_move_rotation(entity, Some(&zero_quat)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn get_rigidbody_no_component_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = written(live_rigidbody(0.0), |out| {
            acacia_rigidbody3d_get(entity, out)
        });
        assert_eq!(status, Err(StatusCode::ComponentNotFound));
    })
    .expect("no world is bound");
}

#[test]
fn get_rigidbody_null_out_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_get(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_rigidbody_null_in_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_set(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn move_position_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_move_position(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn move_rotation_null_pointer_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_rigidbody3d_move_rotation(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "target: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn get_rigidbody_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = written(live_rigidbody(0.0), |out| {
            acacia_rigidbody3d_get(entity, out)
        });
        assert_eq!(status, Err(StatusCode::EntityDead));
    })
    .expect("no world is bound");
}

#[test]
fn get_rigidbody_no_world_returns_internal_error() {
    let status = written(live_rigidbody(0.0), |out| {
        acacia_rigidbody3d_get(FfiEntity(1), out)
    });
    assert_eq!(status, Err(StatusCode::InternalError));
}
