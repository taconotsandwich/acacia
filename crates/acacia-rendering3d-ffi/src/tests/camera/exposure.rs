    fn automatic_camera() -> FfiCamera3D {
        FfiCamera3D {
            exposure_ev100: 11.0,
            exposure_min_ev100: 1.0,
            exposure_max_ev100: 14.0,
            exposure_dark_to_light_speed: 2.0,
            exposure_light_to_dark_speed: 0.5,
            exposure_low_percent: 20.0,
            exposure_high_percent: 80.0,
            exposure_mode: FfiExposureMode::AUTOMATIC,
            has_exposure_mode: 1,
            exposure_metering: FfiExposureMetering::CENTER_WEIGHTED,
            ..perspective_camera(1.0, 0)
        }
    }

    #[test]
    fn camera_automatic_exposure_settings_reach_the_component() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let ffi = automatic_camera();
            assert_eq!(acacia_camera3d_set(entity, Some(&ffi)), StatusCode::Ok);
            let camera = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .expect("the set adds the camera")
                    .clone()
            });
            assert_eq!(
                camera.exposure(),
                acacia_render3d::ExposureSettings::default()
                    .with_mode(Some(acacia_render::camera::ExposureMode::Automatic))
                    .with_ev100(11.0)
                    .with_compensation(0.0)
                    .with_min_ev100(1.0)
                    .with_max_ev100(14.0)
                    .with_dark_to_light_speed(2.0)
                    .with_light_to_dark_speed(0.5)
                    .with_metering(acacia_render3d::ExposureMetering::CenterWeighted)
                    .with_low_percent(20.0)
                    .with_high_percent(80.0)
            );
            assert_eq!(FfiCamera3D::from(&camera), ffi);

            // A camera that chooses no mode takes the project's, whatever mode
            // the struct carries alongside.
            let unset = FfiCamera3D {
                has_exposure_mode: 0,
                ..ffi
            };
            assert_eq!(acacia_camera3d_set(entity, Some(&unset)), StatusCode::Ok);
            let camera = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .unwrap()
                    .clone()
            });
            assert_eq!(camera.exposure().mode, None);
            assert_eq!(get_cam(entity).exposure_mode, FfiExposureMode::FIXED);
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_set_rejects_invalid_automatic_exposure() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let valid = automatic_camera();
            let invalid = [
                FfiCamera3D {
                    has_exposure_mode: 2,
                    ..valid
                },
                FfiCamera3D {
                    exposure_metering: FfiExposureMetering(255),
                    ..valid
                },
                FfiCamera3D {
                    exposure_min_ev100: f32::NAN,
                    ..valid
                },
                FfiCamera3D {
                    exposure_max_ev100: f32::INFINITY,
                    ..valid
                },
                FfiCamera3D {
                    exposure_dark_to_light_speed: -1.0,
                    ..valid
                },
                FfiCamera3D {
                    exposure_light_to_dark_speed: f32::NAN,
                    ..valid
                },
                FfiCamera3D {
                    exposure_low_percent: -5.0,
                    ..valid
                },
                FfiCamera3D {
                    exposure_high_percent: 120.0,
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
    fn camera_exposure_ev100_reads_the_resolved_exposure() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let read = || {
                let mut ev100 = f32::NAN;
                let status = acacia_camera3d_get_exposure_ev100(entity, Out::from(&mut ev100));
                (status, ev100)
            };
            assert_eq!(read().0, StatusCode::ComponentNotFound);
            assert_eq!(
                acacia_camera3d_get_exposure_ev100(entity, Out::null()),
                StatusCode::InvalidArgument
            );

            // A camera that sets no mode is Fixed without project settings.
            let mut unset = automatic_camera();
            unset.has_exposure_mode = 0;
            scope.with_mut(|world| world.add_component(e, camera_from_ffi(unset).unwrap()));
            assert_eq!(read(), (StatusCode::Ok, 11.0));

            // The project default makes it Automatic, at what it adapted to.
            scope.with_mut(|world| {
                world.insert_resource(acacia_render::AcaciaRenderPipelineAsset {
                    default_camera3d_exposure_mode: acacia_render::camera::ExposureMode::Automatic,
                    ..acacia_render::AcaciaRenderPipelineAsset::default()
                });
            });
            let mut adapted = acacia_render3d::AutomaticExposure::default();
            adapted.set(e, 6.5);
            scope.with_mut(|world| world.insert_resource(adapted));
            assert_eq!(read(), (StatusCode::Ok, 6.5));
        })
        .expect("no world is bound");
    }
