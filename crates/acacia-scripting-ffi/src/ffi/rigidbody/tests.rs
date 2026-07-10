use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_ecs::GlobalTransform3D;
    use acacia_physics3d::{
        BodyType, Collider3D, ColliderProps3D, CollisionMatrix3D, Physics3DConfig, PhysicsWorld3D,
        Rigidbody3D,
    };
    use acacia_physics3d_rapier::RapierBackend3D;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiBVec3, FfiBodyType};
    use glam::{Quat, Vec3};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
        world
    }

    fn setup_world_with_physics() -> World {
        let mut world = setup_world();
        world.insert_resource(PhysicsWorld3D::from_backend(Box::new(
            RapierBackend3D::new(),
        )));
        world
    }

    fn make_global(pos: Vec3) -> GlobalTransform3D {
        GlobalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    /// Register a live physics body for `e` from neutral components -- the same
    /// path `physics_sync` uses -- so these tests never touch rapier types.
    fn sync_body(
        world: &mut World,
        e: acacia_core::Entity,
        rb: Rigidbody3D,
        pos: Vec3,
        collider: Option<Collider3D>,
        props: Option<ColliderProps3D>,
    ) {
        let matrix = CollisionMatrix3D::all();
        let config = Physics3DConfig::default();
        world.resource_mut::<PhysicsWorld3D>().sync_entity(
            e,
            &rb,
            &make_global(pos),
            collider.as_ref(),
            props.as_ref(),
            None,
            &matrix,
            &config,
        );
    }

    fn sync_kinematic(world: &mut World, e: acacia_core::Entity) {
        sync_body(
            world,
            e,
            Rigidbody3D {
                body_type: BodyType::Kinematic,
                ..Rigidbody3D::default()
            },
            Vec3::ZERO,
            None,
            None,
        );
    }

    /// Advance the sim one fixed step so a kinematic body's queued next pose
    /// becomes its current pose, then read that pose back through the neutral
    /// facade (the facade exposes the current pose, not the queued one).
    fn stepped_pose(world: &mut World, e: acacia_core::Entity) -> (Vec3, Quat) {
        world
            .resource_mut::<PhysicsWorld3D>()
            .step(&Physics3DConfig::default());
        world.resource::<PhysicsWorld3D>().body_pose(e).unwrap()
    }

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

    fn reset_dispatch_state() {
        clear_world_ptr();
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn live_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
        FfiRigidbody3D {
            gravity_scale,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        }
    }

    fn get_rb(entity: FfiEntity) -> FfiRigidbody3D {
        let mut out = live_rigidbody(f32::NAN);
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    /// Read-your-writes: in deferred mode, `acacia_rigidbody3d_set` then
    /// `acacia_rigidbody3d_get` returns the freshly written value within the same
    /// overlay scope, while the live world stays untouched.
    #[test]
    fn deferred_read_your_writes_gravity_scale() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            crate::conversions::rigidbody_from_ffi(live_rigidbody(1.0)).unwrap(),
        );

        enter_deferred();
        begin_script_overlay();

        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(9.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 9.0, "must read its own write");

        // Live component is untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<acacia_physics3d::Rigidbody3D>(e)
            .unwrap();
        assert_eq!(live.gravity_scale, 1.0, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Field merge: writing the rigidbody with only `gravity_scale` changed (all
    /// other fields carried from the live value) reads the new gravity_scale back
    /// while the untouched fields still match the live component.
    #[test]
    fn deferred_rigidbody_write_merges_over_live() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut base = live_rigidbody(1.0);
        base.linear_damping = 0.75;
        world.add_component(e, crate::conversions::rigidbody_from_ffi(base).unwrap());

        enter_deferred();
        begin_script_overlay();

        // Read live, change only gravity_scale, write back (mirrors a C# wrapper
        // doing `rb.gravityScale = 5.0`).
        let mut next = get_rb(entity);
        next.gravity_scale = 5.0;
        let status = unsafe { acacia_rigidbody3d_set(entity, &next as *const FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);

        let read = get_rb(entity);
        assert_eq!(read.gravity_scale, 5.0, "changed field must read through");
        assert_eq!(
            read.linear_damping, 0.75,
            "untouched field must still match live"
        );

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending rigidbody write must NOT leak
    /// into script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_rigidbody_sees_snapshot() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            crate::conversions::rigidbody_from_ffi(live_rigidbody(1.0)).unwrap(),
        );

        enter_deferred();

        begin_script_overlay();
        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(42.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 42.0, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_rb(entity).gravity_scale,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred rigidbody write is NOT live during the
    /// dispatch scope, but after `flush_domain_commands` the live component
    /// reflects it (the next phase observes the write). The per-script overlay is
    /// also cleared once the scope ends, so no pending write survives the flush.
    #[test]
    fn deferred_rigidbody_write_becomes_live_after_flush() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            crate::conversions::rigidbody_from_ffi(live_rigidbody(1.0)).unwrap(),
        );

        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(9.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_rigidbody(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        assert_eq!(
            world
                .get_component::<acacia_physics3d::Rigidbody3D>(e)
                .unwrap()
                .gravity_scale,
            1.0,
            "live world must not be mutated before flush"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        assert_eq!(
            world
                .get_component::<acacia_physics3d::Rigidbody3D>(e)
                .unwrap()
                .gravity_scale,
            9.0,
            "next phase must observe the flushed rigidbody write"
        );

        clear_world_ptr();
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or deferred command.
    #[test]
    fn non_deferred_rigidbody_writes_are_immediate() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        // Deferred is OFF (editor path).

        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(6.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 6.0);

        let live = world
            .get_component::<acacia_physics3d::Rigidbody3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(
            live.gravity_scale, 6.0,
            "live world reflects write immediately"
        );
        assert!(
            crate::domain_commands::take_domain_commands().is_empty(),
            "immediate path must not defer"
        );

        clear_world_ptr();
    }
}
