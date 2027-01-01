    fn physical_lens_camera() -> FfiCamera3D {
        FfiCamera3D {
            lens_sensor_height: 18.66,
            lens_aperture: 1.4,
            lens_focus_distance: 3.5,
            lens_blade_count: 9,
            lens_blade_rotation: 0.25,
            lens_blade_curvature: 0.5,
            shutter_time: 1.0 / 125.0,
            iso: 400.0,
            exposure_mode: FfiExposureMode::PHYSICAL,
            has_exposure_mode: 1,
            ..perspective_camera(1.0, 0)
        }
    }

    #[test]
    fn camera_lens_shutter_iso_and_mode_reach_the_component() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let ffi = physical_lens_camera();
            assert_eq!(
                acacia_camera3d_set(entity, Some(&ffi)),
                StatusCode::Ok
            );

            let camera = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .expect("the set adds the camera")
                    .clone()
            });
            assert_eq!(
                camera.lens(),
                acacia_render3d::CameraLens::default()
                    .with_field_of_view(1.0)
                    .with_near_clip(0.1)
                    .with_far_clip(1000.0)
                    .with_sensor_height(18.66)
                    .with_aperture(1.4)
                    .with_focus_distance(3.5)
                    .with_blade_count(9)
                    .with_blade_rotation(0.25)
                    .with_blade_curvature(0.5)
            );
            assert_eq!(camera.shutter_time(), 1.0 / 125.0);
            assert_eq!(camera.iso(), 400.0);
            assert_eq!(
                camera.exposure().mode,
                Some(acacia_render::camera::ExposureMode::Physical)
            );
            assert_eq!(FfiCamera3D::from(&camera), ffi);
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_default_carries_the_default_lens_and_the_project_exposure_mode() {
    crate::register();
        let ffi = FfiCamera3D::default();
        let lens = acacia_render3d::CameraLens::default();
        assert_eq!(ffi.lens_field_of_view, lens.field_of_view);
        assert_eq!(ffi.lens_near_clip, lens.near_clip);
        assert_eq!(ffi.lens_far_clip, lens.far_clip);
        assert_eq!(ffi.lens_sensor_height, lens.sensor_height);
        assert_eq!(ffi.lens_aperture, lens.aperture);
        assert_eq!(ffi.lens_focus_distance, lens.focus_distance);
        assert_eq!(ffi.lens_blade_count, lens.blade_count);
        assert_eq!(ffi.lens_blade_rotation, lens.blade_rotation);
        assert_eq!(ffi.lens_blade_curvature, lens.blade_curvature);
        assert_eq!(ffi.shutter_time, 1.0 / 50.0);
        assert_eq!(ffi.iso, 100.0);
        assert_eq!(ffi.has_exposure_mode, 0);
        assert_eq!(ffi.exposure_mode, FfiExposureMode::FIXED);
    }

    #[test]
    fn camera_set_rejects_invalid_lens_shutter_iso_and_mode() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let valid = physical_lens_camera();
            let invalid = [
                FfiCamera3D {
                    lens_field_of_view: 0.0,
                    ..valid
                },
                FfiCamera3D {
                    lens_field_of_view: std::f32::consts::PI,
                    ..valid
                },
                FfiCamera3D {
                    lens_near_clip: 0.0,
                    ..valid
                },
                FfiCamera3D {
                    lens_far_clip: valid.lens_near_clip,
                    ..valid
                },
                FfiCamera3D {
                    lens_sensor_height: 0.0,
                    ..valid
                },
                FfiCamera3D {
                    lens_aperture: f32::NAN,
                    ..valid
                },
                FfiCamera3D {
                    lens_focus_distance: -1.0,
                    ..valid
                },
                FfiCamera3D {
                    lens_blade_count: 2,
                    ..valid
                },
                FfiCamera3D {
                    lens_blade_rotation: f32::INFINITY,
                    ..valid
                },
                FfiCamera3D {
                    lens_blade_curvature: 1.5,
                    ..valid
                },
                FfiCamera3D {
                    shutter_time: 0.0,
                    ..valid
                },
                FfiCamera3D {
                    iso: -100.0,
                    ..valid
                },
                FfiCamera3D {
                    exposure_mode: FfiExposureMode(255),
                    ..valid
                },
            ];
            for cam in invalid {
                assert_eq!(
                    acacia_camera3d_set(entity, Some(&cam)),
                    StatusCode::InvalidArgument,
                    "{cam:?} must be rejected"
                );
            }
            scope.with_mut(|world| {
                assert!(
                    world
                        .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(
                            entity
                        ))
                        .is_none()
                );
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_unrelated_ffi_write_preserves_authored_lens() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let authored = camera_from_ffi(physical_lens_camera()).unwrap();
            scope.with_mut(|world| world.add_component(e, authored.clone()));

            let mut ffi = get_cam(entity);
            ffi.priority = 12;
            assert_eq!(
                acacia_camera3d_set(entity, Some(&ffi)),
                StatusCode::Ok
            );

            scope.with_mut(|world| {
                let camera = world.get_component::<acacia_render3d::Camera3D>(e).unwrap();
                assert_eq!(camera.priority(), 12);
                assert_eq!(camera.lens(), authored.lens());
                assert_eq!(camera.shutter_time(), authored.shutter_time());
                assert_eq!(camera.iso(), authored.iso());
                assert_eq!(camera.exposure().mode, authored.exposure().mode);
            });
        })
        .expect("no world is bound");
    }

    /// The deferred overlay carries the lens, shutter, ISO and exposure mode, so
    /// a script reads back what it wrote before the write lands.
    #[test]
    fn deferred_read_your_writes_lens_and_exposure_mode() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                world.add_component(e, camera_from_ffi(perspective_camera(1.0, 0)).unwrap())
            });

            enter_deferred();
            begin_script_overlay();

            let written = physical_lens_camera();
            assert_eq!(
                acacia_camera3d_set(entity, Some(&written)),
                StatusCode::Ok
            );
            assert_eq!(get_cam(entity), written, "must read its own write");

            end_script_overlay();
            exit_deferred();
            let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
        })
        .expect("no world is bound");
    }
