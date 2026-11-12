#[test]
fn set_transform_3d_batch_deferred_reads_through_and_flushes() {
    let (mut world, entity) = setup();
    let e = acacia_core::Entity::from(entity);
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        let entities = [entity];
        let transforms = [sample_transform(8.0, 9.0, 10.0)];
        let mut statuses = [StatusCode::InternalError];
        // SAFETY: each buffer is a live local array of `entities.len()` items.
        let status = unsafe {
            acacia_entity_set_transform_3d_batch(
                entities.as_ptr(),
                transforms.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok]);
        assert_eq!(get_transform(entity), transforms[0]);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<LocalTransform3D>(e).unwrap().position,
                Vec3::ZERO,
                "deferred batch write must not touch the live world before flush"
            );
        });

        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();
    crate::script_commands::flush_core_commands(&mut world);

    let live = world.get_component::<LocalTransform3D>(e).unwrap();
    assert_eq!(live.position, Vec3::new(8.0, 9.0, 10.0));
    assert_eq!(live.scale, Vec3::new(3.0, 4.0, 5.0));
}

#[test]
fn get_global_transform_3d_batch_reports_partial_statuses() {
    let (mut world, entity) = setup();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let e = acacia_core::Entity::from(entity);
    let missing_global = world.spawn();
    world.add_component(
        e,
        GlobalTransform3D {
            position: Vec3::new(11.0, 12.0, 13.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(2.0, 2.0, 2.0),
        },
    );
    enter_world(&mut world, |_| {
        let entities = [entity, FfiEntity::from(missing_global)];
        let sentinel = sample_transform(f32::NAN, f32::NAN, f32::NAN);
        let mut out = [sentinel, sentinel];
        let mut statuses = [StatusCode::Ok, StatusCode::Ok];
        // SAFETY: each buffer is a live local array of `entities.len()` items.
        let status = unsafe {
            acacia_entity_get_global_transform_3d_batch(
                entities.as_ptr(),
                out.as_mut_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(statuses[0], StatusCode::Ok);
        assert_eq!(statuses[1], StatusCode::ComponentNotFound);
        assert_eq!(
            out[0].position,
            FfiVec3 {
                x: 11.0,
                y: 12.0,
                z: 13.0
            }
        );
        assert!(
            out[1].position.x.is_nan(),
            "failed item must leave the corresponding output unchanged"
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_position_3d_batch_deferred_reads_through_and_flushes() {
    let (mut world, entity) = setup();
    let e = acacia_core::Entity::from(entity);
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        let entities = [entity];
        let positions = [FfiVec3 {
            x: 14.0,
            y: 15.0,
            z: 16.0,
        }];
        let mut statuses = [StatusCode::InternalError];
        // SAFETY: each buffer is a live local array of `entities.len()` items.
        let status = unsafe {
            acacia_entity_set_position_3d_batch(
                entities.as_ptr(),
                positions.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok]);
        assert_eq!(get_position(entity), positions[0]);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<LocalTransform3D>(e).unwrap().position,
                Vec3::ZERO,
                "deferred batch write must not touch the live world before flush"
            );
        });

        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();
    crate::script_commands::flush_core_commands(&mut world);

    let live = world.get_component::<LocalTransform3D>(e).unwrap();
    assert_eq!(live.position, Vec3::new(14.0, 15.0, 16.0));
    assert_eq!(
        live.scale,
        Vec3::new(2.0, 3.0, 4.0),
        "position-only batch writes must preserve other fields"
    );
}

#[test]
fn get_position_3d_batch_reports_partial_statuses() {
    let (mut world, entity) = setup();
    let missing_local = world.spawn();
    enter_world(&mut world, |_| {
        let entities = [entity, FfiEntity::from(missing_local)];
        let sentinel = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let mut out = [sentinel, sentinel];
        let mut statuses = [StatusCode::Ok, StatusCode::Ok];
        // SAFETY: each buffer is a live local array of `entities.len()` items.
        let status = unsafe {
            acacia_entity_get_position_3d_batch(
                entities.as_ptr(),
                out.as_mut_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(statuses[0], StatusCode::Ok);
        assert_eq!(statuses[1], StatusCode::ComponentNotFound);
        assert_eq!(
            out[0],
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        );
        assert!(
            out[1].x.is_nan(),
            "failed item must leave the corresponding output unchanged"
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_global_position_and_rotation_3d_batches_report_partial_statuses() {
    let (mut world, entity) = setup();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let e = acacia_core::Entity::from(entity);
    let missing_global = world.spawn();
    world.add_component(
        e,
        GlobalTransform3D {
            position: Vec3::new(21.0, 22.0, 23.0),
            rotation: Quat::from_rotation_y(0.75),
            scale: Vec3::ONE,
        },
    );
    enter_world(&mut world, |_| {
        let entities = [entity, FfiEntity::from(missing_global)];
        let sentinel_position = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let sentinel_rotation = FfiQuat {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
            w: f32::NAN,
        };
        let mut positions = [sentinel_position, sentinel_position];
        let mut rotations = [sentinel_rotation, sentinel_rotation];
        let mut position_statuses = [StatusCode::Ok, StatusCode::Ok];
        let mut rotation_statuses = [StatusCode::Ok, StatusCode::Ok];

        // SAFETY: each buffer is a live local array of `entities.len()` items.
        let position_status = unsafe {
            acacia_entity_get_global_position_3d_batch(
                entities.as_ptr(),
                positions.as_mut_ptr(),
                position_statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        // SAFETY: each buffer is a live local array of `entities.len()` items.
        let rotation_status = unsafe {
            acacia_entity_get_global_rotation_3d_batch(
                entities.as_ptr(),
                rotations.as_mut_ptr(),
                rotation_statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(position_status, StatusCode::ComponentNotFound);
        assert_eq!(rotation_status, StatusCode::ComponentNotFound);
        assert_eq!(
            position_statuses,
            [StatusCode::Ok, StatusCode::ComponentNotFound]
        );
        assert_eq!(
            rotation_statuses,
            [StatusCode::Ok, StatusCode::ComponentNotFound]
        );
        assert_eq!(
            positions[0],
            FfiVec3 {
                x: 21.0,
                y: 22.0,
                z: 23.0
            }
        );
        assert_eq!(Quat::from(rotations[0]), Quat::from_rotation_y(0.75));
        assert!(
            positions[1].x.is_nan() && rotations[1].x.is_nan(),
            "failed items must leave outputs unchanged"
        );
    })
    .expect("no world is bound");
}

#[test]
fn single_value_arguments_report_uniform_errors() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_entity_get_transform_3d(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(crate::error_buffer::peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_entity_set_position_3d(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "position: null pointer"
        );
        assert_eq!(
            acacia_entity_teleport_transform_3d(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "transform: null pointer"
        );
        assert_eq!(
            acacia_entity_get_global_rotation_3d(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(crate::error_buffer::peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn batch_arguments_report_uniform_errors() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        let null_entities = std::ptr::null();
        // SAFETY: a null buffer with a zero count is an empty batch.
        let status = unsafe {
            acacia_entity_get_position_3d_batch(
                null_entities,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let entities = [entity];
        // SAFETY: `entities` holds one item; the null `out` is rejected unread.
        let status = unsafe {
            acacia_entity_get_position_3d_batch(
                entities.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "out: null pointer with length 1"
        );

        let storage = [0u32; 4];
        let misaligned = storage
            .as_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<FfiVec3>();
        // SAFETY: `entities` holds one item; the misaligned pointer is
        // rejected unread.
        let status = unsafe {
            acacia_entity_set_position_3d_batch(
                entities.as_ptr(),
                misaligned,
                std::ptr::null_mut(),
                1,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            format!(
                "positions: misaligned pointer for alignment {}",
                align_of::<FfiVec3>()
            )
        );

        let positions = [FfiVec3 {
            x: 6.0,
            y: 7.0,
            z: 8.0,
        }];
        // SAFETY: both buffers hold one item; null `statuses` records none.
        let status = unsafe {
            acacia_entity_set_position_3d_batch(
                entities.as_ptr(),
                positions.as_ptr(),
                std::ptr::null_mut(),
                1,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_position(entity), positions[0]);
    })
    .expect("no world is bound");
}
