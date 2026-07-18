    #[test]
    fn set_and_get_rigidbody_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let rb = FfiRigidbody3D {
            gravity_scale: 2.0,
            linear_damping: 0.5,
            angular_damping: 0.1,
            mass_override: 10.0,
            freeze_rotation: FfiBVec3 { x: 1, y: 0, z: 1 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::KINEMATIC,
            ccd_enabled: 1,
            has_mass_override: 1,
        };

        let status = unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.gravity_scale, 2.0);
        assert_eq!(out.linear_damping, 0.5);
        assert_eq!(out.angular_damping, 0.1);
        assert_eq!(out.mass_override, 10.0);
        assert_eq!(out.freeze_rotation.x, 1);
        assert_eq!(out.freeze_rotation.y, 0);
        assert_eq!(out.freeze_rotation.z, 1);
        assert_eq!(out.body_type, FfiBodyType::KINEMATIC);
        assert_eq!(out.ccd_enabled, 1);
        assert_eq!(out.has_mass_override, 1);

        clear_world_ptr();
    }

    #[test]
    fn rigidbody3d_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut rb = FfiRigidbody3D {
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };

        rb.body_type = FfiBodyType(255);
        assert_eq!(
            unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) },
            StatusCode::InvalidArgument
        );

        rb.body_type = FfiBodyType::DYNAMIC;
        rb.gravity_scale = f32::NAN;
        assert_eq!(
            unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) },
            StatusCode::InvalidArgument
        );

        rb.gravity_scale = 1.0;
        rb.has_mass_override = 1;
        rb.mass_override = 0.0;
        assert_eq!(
            unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn rigidbody3d_operations_reject_invalid_vectors_before_world_lookup() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let invalid_vec = FfiVec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };

        assert_eq!(
            unsafe { acacia_rigidbody3d_add_force(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_set_velocity(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_position(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );

        let zero_quat = FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_rotation(entity, &zero_quat) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn get_rigidbody_no_component_returns_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn get_rigidbody_null_out_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_rigidbody_null_in_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_mass_prefers_live_physics_body() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        // A live body whose mass comes from collider density (~8.38 for a unit
        // sphere at density 2.0), deliberately larger than the component's
        // mass_override so the FFI must be reading the live body, not the
        // component.
        sync_body(
            &mut world,
            e,
            Rigidbody3D::default(),
            Vec3::ZERO,
            Some(Collider3D::sphere(1.0)),
            Some(ColliderProps3D {
                density: 2.0,
                ..ColliderProps3D::default()
            }),
        );
        world.add_component(
            e,
            acacia_physics3d::Rigidbody3D {
                mass_override: Some(2.0),
                ..Default::default()
            },
        );

        let mass = unsafe { acacia_rigidbody3d_get_mass(entity) };
        assert!(mass > 2.0);

        clear_world_ptr();
    }

    #[test]
    fn center_of_mass_reads_live_physics_body() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        sync_body(
            &mut world,
            e,
            Rigidbody3D::default(),
            Vec3::new(2.0, 3.0, 4.0),
            Some(Collider3D::sphere(1.0)),
            None,
        );

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_rigidbody3d_get_center_of_mass(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((out.x, out.y, out.z), (2.0, 3.0, 4.0));

        clear_world_ptr();
    }

    #[test]
    fn sleep_and_wake_up_mutate_live_physics_body() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        sync_body(
            &mut world,
            e,
            Rigidbody3D::default(),
            Vec3::ZERO,
            None,
            None,
        );

        let sleep_status = unsafe { acacia_rigidbody3d_sleep(entity) };
        assert_eq!(sleep_status, StatusCode::Ok);
        assert_eq!(unsafe { acacia_rigidbody3d_is_sleeping(entity) }, 1);

        let wake_status = unsafe { acacia_rigidbody3d_wake_up(entity) };
        assert_eq!(wake_status, StatusCode::Ok);
        assert_eq!(unsafe { acacia_rigidbody3d_is_sleeping(entity) }, 0);

        clear_world_ptr();
    }

    #[test]
    fn move_position_sets_kinematic_next_position() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        sync_kinematic(&mut world, e);

        let target = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let status = unsafe { acacia_rigidbody3d_move_position(entity, &target) };
        assert_eq!(status, StatusCode::Ok);

        let (pos, _rot) = stepped_pose(&mut world, e);
        assert_eq!((pos.x, pos.y, pos.z), (4.0, 5.0, 6.0));

        clear_world_ptr();
    }

    #[test]
    fn move_rotation_sets_kinematic_next_rotation() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        sync_kinematic(&mut world, e);

        let target_quat = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let target = FfiQuat::from(target_quat);
        let status = unsafe { acacia_rigidbody3d_move_rotation(entity, &target) };
        assert_eq!(status, StatusCode::Ok);

        let (_pos, rot) = stepped_pose(&mut world, e);
        assert!(
            (rot.x - target_quat.x).abs() < 1e-5
                && (rot.y - target_quat.y).abs() < 1e-5
                && (rot.z - target_quat.z).abs() < 1e-5
                && (rot.w - target_quat.w).abs() < 1e-5
        );

        clear_world_ptr();
    }

    #[test]
    fn move_position_and_rotation_preserve_same_step_target() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        sync_kinematic(&mut world, e);

        let target_position = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let target_quat = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let target_rotation = FfiQuat::from(target_quat);
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_position(entity, &target_position) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_rotation(entity, &target_rotation) },
            StatusCode::Ok
        );

        let (pos, rot) = stepped_pose(&mut world, e);
        assert_eq!((pos.x, pos.y, pos.z), (4.0, 5.0, 6.0));
        assert!(
            (rot.x - target_quat.x).abs() < 1e-5
                && (rot.y - target_quat.y).abs() < 1e-5
                && (rot.z - target_quat.z).abs() < 1e-5
                && (rot.w - target_quat.w).abs() < 1e-5
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_move_position_and_rotation_replay_preserves_same_step_target() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);
        acacia_scripting_core::script_commands::exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        sync_kinematic(&mut world, e);

        let target_position = FfiVec3 {
            x: 7.0,
            y: 8.0,
            z: 9.0,
        };
        let target_quat = glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let target_rotation = FfiQuat::from(target_quat);
        acacia_scripting_core::script_commands::enter_deferred();
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_position(entity, &target_position) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_rotation(entity, &target_rotation) },
            StatusCode::Ok
        );
        acacia_scripting_core::script_commands::exit_deferred();

        crate::domain_commands::flush_domain_commands(&mut world);
        let (pos, rot) = stepped_pose(&mut world, e);
        assert_eq!((pos.x, pos.y, pos.z), (7.0, 8.0, 9.0));
        assert!(
            (rot.x - target_quat.x).abs() < 1e-5
                && (rot.y - target_quat.y).abs() < 1e-5
                && (rot.z - target_quat.z).abs() < 1e-5
                && (rot.w - target_quat.w).abs() < 1e-5
        );

        clear_world_ptr();
    }

    #[test]
    fn move_position_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_move_position(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn move_rotation_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_move_rotation(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_rigidbody_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_rigidbody_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status =
            unsafe { acacia_rigidbody3d_get(FfiEntity(1), &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::InternalError);
    }

