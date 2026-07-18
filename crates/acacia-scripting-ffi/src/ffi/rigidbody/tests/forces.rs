    #[test]
    fn add_force_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_force(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_impulse(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_torque_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_torque(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_torque_impulse_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_torque_impulse(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_null_force_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, std::ptr::null(), &point) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_null_point_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_null_impulse_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, std::ptr::null(), &point) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_null_point_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let impulse = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_non_finite_force_returns_invalid_argument() {
        clear_world_ptr();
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
        clear_world_ptr();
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
        clear_world_ptr();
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
        clear_world_ptr();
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
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_immediate_writes_to_buffer() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
        set_world_ptr(&mut world as *mut World);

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

        let buf = world
            .get_resource::<acacia_physics3d::ForceBuffer3D>()
            .unwrap();
        assert_eq!(buf.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_immediate_writes_to_buffer() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
        set_world_ptr(&mut world as *mut World);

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

        let buf = world
            .get_resource::<acacia_physics3d::ForceBuffer3D>()
            .unwrap();
        assert_eq!(buf.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn deferred_add_force_at_point_enqueues_command() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
        set_world_ptr(&mut world as *mut World);
        acacia_scripting_core::script_commands::exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();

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

        acacia_scripting_core::script_commands::enter_deferred();
        let status = unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) };
        assert_eq!(status, StatusCode::Ok);
        acacia_scripting_core::script_commands::exit_deferred();

        // Nothing in the buffer yet.
        assert_eq!(
            world
                .get_resource::<acacia_physics3d::ForceBuffer3D>()
                .unwrap()
                .len(),
            0
        );

        crate::domain_commands::flush_domain_commands(&mut world);
        assert_eq!(
            world
                .get_resource::<acacia_physics3d::ForceBuffer3D>()
                .unwrap()
                .len(),
            1
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_add_impulse_at_point_enqueues_command() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics3d::ForceBuffer3D::default());
        set_world_ptr(&mut world as *mut World);
        acacia_scripting_core::script_commands::exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();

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

        acacia_scripting_core::script_commands::enter_deferred();
        let status = unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) };
        assert_eq!(status, StatusCode::Ok);
        acacia_scripting_core::script_commands::exit_deferred();

        // Nothing in the buffer yet.
        assert_eq!(
            world
                .get_resource::<acacia_physics3d::ForceBuffer3D>()
                .unwrap()
                .len(),
            0
        );

        crate::domain_commands::flush_domain_commands(&mut world);
        assert_eq!(
            world
                .get_resource::<acacia_physics3d::ForceBuffer3D>()
                .unwrap()
                .len(),
            1
        );

        clear_world_ptr();
    }

    #[test]
    fn get_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_get_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set_velocity(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_angular_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status =
            unsafe { acacia_rigidbody3d_get_angular_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_angular_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set_angular_velocity(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_force(entity, &force as *const FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_velocity_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_rigidbody3d_get_velocity(entity, &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_velocity_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let vel = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_rigidbody3d_set_velocity(entity, &vel as *const FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn add_force_no_world_returns_internal_error() {
        clear_world_ptr();
        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force(FfiEntity(1), &force as *const FfiVec3) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_velocity_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_get_velocity(FfiEntity(1), &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Deferred read-through overlay (read-your-writes) ---

    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };

