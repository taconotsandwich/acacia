    fn posed_camera_world() -> World {
        let mut world = setup_world();
        world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
        world
    }

    fn posed_camera(
        world: &mut World,
        cam: FfiCamera3D,
        position: glam::Vec3,
        rotation: glam::Quat,
    ) -> FfiEntity {
        let entity = cross_world(world, || acacia_entity_create());
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(cam).unwrap());
        world.add_component(
            e,
            acacia_ecs::GlobalTransform3D {
                position,
                rotation,
                scale: glam::Vec3::ONE,
            },
        );
        entity
    }

    fn ortho_camera(priority: i32) -> FfiCamera3D {
        FfiCamera3D {
            fov: 1.0,
            aspect: 16.0 / 9.0,
            orthographic_size: 20.0,
            near: 0.1,
            far: 1000.0,
            priority,
            projection_type: FfiProjectionType::ORTHOGRAPHIC,
            ..Default::default()
        }
    }

    #[test]
    fn world_to_screen_z_is_view_depth_in_world_units() {
        let mut world = posed_camera_world();
        enter_world(&mut world, |scope| {
            let entity = scope.with_mut(|world| {
                posed_camera(
                    world,
                    perspective_camera(1.0, 1),
                    glam::Vec3::ZERO,
                    glam::Quat::IDENTITY,
                )
            });

            let wp = FfiVec3 {
                x: 3.0,
                y: 2.0,
                z: 20.0,
            };
            let mut screen = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_world_to_screen(
                    entity,
                    &wp as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut screen as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            // Camera at the origin looking +Z: the point's view depth is its Z.
            assert!(
                (screen.z - 20.0).abs() < 1e-3,
                "z = {}, want 20.0 (view depth in world units)",
                screen.z
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn screen_to_world_round_trips_at_world_depth() {
        let mut world = posed_camera_world();
        enter_world(&mut world, |scope| {
            let position = glam::Vec3::new(5.0, 1.0, -2.0);
            let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
            let entity = scope.with_mut(|world| {
                posed_camera(world, perspective_camera(1.0, 1), position, rotation)
            });

            let forward = rotation * glam::Vec3::Z;
            let p = position + forward * 12.0 + glam::Vec3::Y * 1.5;

            let wp = FfiVec3 {
                x: p.x,
                y: p.y,
                z: p.z,
            };
            let mut screen = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_world_to_screen(
                    entity,
                    &wp as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut screen as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            // The up-offset is perpendicular to forward, so depth is exactly 12.
            assert!(
                (screen.z - 12.0).abs() < 1e-3,
                "depth = {}, want 12.0",
                screen.z
            );

            let mut back = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_screen_to_world(
                    entity,
                    &screen as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut back as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(
                (back.x - p.x).abs() < 1e-2
                    && (back.y - p.y).abs() < 1e-2
                    && (back.z - p.z).abs() < 1e-2,
                "round trip <{}, {}, {}> != <{}, {}, {}>",
                back.x,
                back.y,
                back.z,
                p.x,
                p.y,
                p.z
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn screen_to_world_depth_zero_is_the_camera_position() {
        let mut world = posed_camera_world();
        enter_world(&mut world, |scope| {
            let position = glam::Vec3::new(7.0, 4.0, 7.0);
            let entity = scope.with_mut(|world| {
                posed_camera(
                    world,
                    perspective_camera(1.0, 1),
                    position,
                    glam::Quat::IDENTITY,
                )
            });

            let sp = FfiVec3 {
                x: 800.0,
                y: 450.0,
                z: 0.0,
            };
            let mut back = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_screen_to_world(
                    entity,
                    &sp as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut back as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            // A perspective pixel ray passes through the camera, where depth is zero.
            assert!(
                (back.x - position.x).abs() < 1e-3
                    && (back.y - position.y).abs() < 1e-3
                    && (back.z - position.z).abs() < 1e-3,
                "depth 0 -> <{}, {}, {}>, want the camera position",
                back.x,
                back.y,
                back.z
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn screen_point_to_ray_center_matches_camera_forward() {
        let mut world = posed_camera_world();
        enter_world(&mut world, |scope| {
            let entity = scope.with_mut(|world| {
                posed_camera(
                    world,
                    perspective_camera(1.0, 1),
                    glam::Vec3::ZERO,
                    glam::Quat::IDENTITY,
                )
            });

            let mut origin = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let mut dir = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_screen_point_to_ray(
                    entity,
                    800.0,
                    450.0,
                    1600.0,
                    900.0,
                    &mut origin as *mut FfiVec3,
                    &mut dir as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(
                dir.z > 0.999 && dir.x.abs() < 1e-3 && dir.y.abs() < 1e-3,
                "center ray dir <{}, {}, {}>, want +Z",
                dir.x,
                dir.y,
                dir.z
            );
            let len = (dir.x * dir.x + dir.y * dir.y + dir.z * dir.z).sqrt();
            assert!((len - 1.0).abs() < 1e-4, "direction not normalized: {len}");
            // The origin sits on the near plane, not at the camera.
            assert!(
                (origin.z - 0.1).abs() < 1e-3 && origin.x.abs() < 1e-3 && origin.y.abs() < 1e-3,
                "origin <{}, {}, {}>, want <0, 0, 0.1>",
                origin.x,
                origin.y,
                origin.z
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn screen_point_to_ray_passes_through_projected_point() {
        let mut world = posed_camera_world();
        enter_world(&mut world, |scope| {
            let position = glam::Vec3::new(5.0, 1.0, -2.0);
            let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
            let entity = scope.with_mut(|world| {
                posed_camera(world, perspective_camera(1.0, 1), position, rotation)
            });

            let forward = rotation * glam::Vec3::Z;
            let right = rotation * glam::Vec3::X;
            let p = position + forward * 9.0 + right * 2.0 - glam::Vec3::Y * 1.0;

            let wp = FfiVec3 {
                x: p.x,
                y: p.y,
                z: p.z,
            };
            let mut screen = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_world_to_screen(
                    entity,
                    &wp as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut screen as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            let mut origin = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let mut dir = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_screen_point_to_ray(
                    entity,
                    screen.x,
                    screen.y,
                    1600.0,
                    900.0,
                    &mut origin as *mut FfiVec3,
                    &mut dir as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            let d = glam::Vec3::new(dir.x, dir.y, dir.z);
            let to_p = p - glam::Vec3::new(origin.x, origin.y, origin.z);
            assert!(to_p.dot(d) > 0.0, "projected point is behind the ray");
            let off_axis = to_p.cross(d).length() / to_p.length();
            assert!(
                off_axis < 1e-3,
                "projected point misses its pick ray by sin(angle) = {off_axis}"
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn orthographic_screen_world_round_trip() {
        let mut world = posed_camera_world();
        enter_world(&mut world, |scope| {
            let entity = scope.with_mut(|world| {
                posed_camera(
                    world,
                    ortho_camera(1),
                    glam::Vec3::ZERO,
                    glam::Quat::IDENTITY,
                )
            });

            let wp = FfiVec3 {
                x: 3.0,
                y: -2.0,
                z: 25.0,
            };
            let mut screen = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_world_to_screen(
                    entity,
                    &wp as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut screen as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(
                (screen.z - 25.0).abs() < 1e-3,
                "ortho depth = {}, want 25.0",
                screen.z
            );

            let mut back = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_screen_to_world(
                    entity,
                    &screen as *const FfiVec3,
                    1600.0,
                    900.0,
                    &mut back as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(
                (back.x - 3.0).abs() < 1e-2
                    && (back.y + 2.0).abs() < 1e-2
                    && (back.z - 25.0).abs() < 1e-2,
                "ortho round trip <{}, {}, {}> != <3, -2, 25>",
                back.x,
                back.y,
                back.z
            );

            // Orthographic pixel rays are parallel to the camera forward axis.
            let mut origin = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let mut dir = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe {
                acacia_camera3d_screen_point_to_ray(
                    entity,
                    200.0,
                    100.0,
                    1600.0,
                    900.0,
                    &mut origin as *mut FfiVec3,
                    &mut dir as *mut FfiVec3,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(
                dir.z > 0.999,
                "ortho off-center ray dir <{}, {}, {}>, want +Z",
                dir.x,
                dir.y,
                dir.z
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn screen_point_to_ray_null_ptrs() {
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                FfiEntity(1),
                400.0,
                300.0,
                800.0,
                600.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn screen_point_to_ray_no_world() {
        let mut origin = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut dir = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_point_to_ray(
                FfiEntity(1),
                400.0,
                300.0,
                800.0,
                600.0,
                &mut origin as *mut FfiVec3,
                &mut dir as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Deferred read-through overlay (read-your-writes) ---

    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };
