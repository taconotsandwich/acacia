    #[test]
    fn camera_effects_reach_the_component_and_come_back() {
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let ffi = FfiCamera3D {
                effects: acacia_render3d::CameraEffects::ALL.bits(),
                ..FfiCamera3D::default()
            };
            assert_eq!(
                unsafe { acacia_camera3d_set(entity, &ffi as *const FfiCamera3D) },
                StatusCode::Ok
            );
            let camera = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .expect("the set adds the camera")
                    .clone()
            });
            assert_eq!(camera.effects, acacia_render3d::CameraEffects::ALL);

            let mut out = FfiCamera3D::default();
            assert_eq!(
                unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) },
                StatusCode::Ok
            );
            assert_eq!(out.effects, 3);

        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_draws_no_effect_by_default_and_rejects_unknown_effects() {
        assert_eq!(FfiCamera3D::default().effects, 0);

        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let ffi = FfiCamera3D {
                effects: 0b100,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                unsafe { acacia_camera3d_set(entity, &ffi as *const FfiCamera3D) },
                StatusCode::InvalidArgument
            );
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
