    fn reset_dispatch_state() {
    crate::register();
        exit_deferred();
        end_script_overlay();
        let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
    }

    fn perspective_camera(fov: f32, priority: i32) -> FfiCamera3D {
        FfiCamera3D {
            lens_field_of_view: fov,
            aspect: 16.0 / 9.0,
            orthographic_size: 20.0,
            lens_near_clip: 0.1,
            lens_far_clip: 1000.0,
            priority,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        }
    }

    fn get_cam(entity: FfiEntity) -> FfiCamera3D {
        let (status, out) = out_value(|out| acacia_camera3d_get(entity, out));
        assert_eq!(status, StatusCode::Ok);
        out
    }

    /// Read-your-writes: in deferred mode, `acacia_camera3d_set` then
    /// `acacia_camera3d_get` returns the freshly written value within the same
    /// overlay scope, while the live world stays untouched.
    #[test]
    fn deferred_read_your_writes_fov() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap())
            });

            enter_deferred();
            begin_script_overlay();

            let status = acacia_camera3d_set(entity, Some(&perspective_camera(1.2, 1)));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(get_cam(entity).lens_field_of_view, 1.2, "must read its own write");

            // Live component is untouched (write was only deferred + overlaid).
            let live = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(e)
                    .unwrap()
                    .clone()
            });
            let live_ffi = FfiCamera3D::from(&live);
            assert_eq!(live_ffi.lens_field_of_view, 0.5, "live world must not be mutated");

            end_script_overlay();
            exit_deferred();
            let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
        })
        .expect("no world is bound");
    }

    /// Field merge: `acacia_camera3d_set_culling_mask` changes only `culling_mask`
    /// and carries every other field from live, so a full getter returns the new
    /// mask while the untouched fields still match the live component.
    #[test]
    fn deferred_culling_mask_write_merges_over_live() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let live_camera = FfiCamera3D {
                exposure_ev100: -2.0,
                exposure_compensation: 0.75,
                ..perspective_camera(0.7, 9)
            };
            scope.with_mut(|world| world.add_component(e, camera_from_ffi(live_camera).unwrap()));

            enter_deferred();
            begin_script_overlay();

            let status = acacia_camera3d_set_culling_mask(entity, 0b1011);
            assert_eq!(status, StatusCode::Ok);

            let read = get_cam(entity);
            assert_eq!(read.culling_mask, 0b1011, "changed field must read through");
            assert_eq!(read.priority, 9, "untouched priority must match live");
            assert_eq!(read.exposure_ev100, -2.0, "untouched EV100 must match live");
            assert_eq!(
                read.exposure_compensation, 0.75,
                "untouched compensation must match live"
            );

            end_script_overlay();
            exit_deferred();
            let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
        })
        .expect("no world is bound");
    }

    /// Cross-script snapshot: script A's pending camera write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_camera_sees_snapshot() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap())
            });

            enter_deferred();

            begin_script_overlay();
            let status = acacia_camera3d_set(entity, Some(&perspective_camera(1.4, 1)));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(get_cam(entity).lens_field_of_view, 1.4, "A sees its own write");
            end_script_overlay();

            begin_script_overlay();
            assert_eq!(
                get_cam(entity).lens_field_of_view,
                0.5,
                "B must see the start-of-phase snapshot, not A's pending write"
            );
            end_script_overlay();

            exit_deferred();
            let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
        })
        .expect("no world is bound");
    }

    /// Cross-phase visibility: a deferred camera write is NOT live during the
    /// dispatch scope, but after `flush_domain_commands` the live component
    /// reflects it (the next phase observes the write). The per-script overlay is
    /// also cleared once the scope ends, so no pending write survives the flush.
    #[test]
    fn deferred_camera_write_becomes_live_after_flush() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap())
            });

            enter_deferred();

            // Dispatch scope: write is deferred + overlaid, not applied to the world.
            begin_script_overlay();
            let status = acacia_camera3d_set(entity, Some(&perspective_camera(1.3, 1)));
            assert_eq!(status, StatusCode::Ok);
            end_script_overlay();

            // Overlay cleared at scope end; live component still at the old value.
            assert!(
                crate::overlays::overlay_get_camera(e).is_none(),
                "overlay must be cleared after the script scope"
            );
            let before = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(e)
                    .unwrap()
                    .clone()
            });
            assert_eq!(
                FfiCamera3D::from(&before).lens_field_of_view,
                0.5,
                "live world must not be mutated before flush"
            );

            exit_deferred();
            scope.with_mut(acacia_scripting_ffi::domain_commands::flush_domain_commands);

            let after = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(e)
                    .unwrap()
                    .clone()
            });
            assert_eq!(
                FfiCamera3D::from(&after).lens_field_of_view,
                1.3,
                "next phase must observe the flushed camera write"
            );
        })
        .expect("no world is bound");
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or deferred command.
    #[test]
    fn non_deferred_camera_writes_are_immediate() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            // Deferred is OFF (editor path).

            let status = acacia_camera3d_set(entity, Some(&perspective_camera(1.1, 3)));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(get_cam(entity).lens_field_of_view, 1.1);

            let live = scope.with_mut(|world| {
                world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .unwrap()
                    .clone()
            });
            assert_eq!(
                FfiCamera3D::from(&live).lens_field_of_view,
                1.1,
                "live world reflects write immediately"
            );
            assert!(
                acacia_scripting_ffi::domain_commands::take_domain_commands().is_empty(),
                "immediate path must not defer"
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn deferred_camera_zone_layers_survive_unrelated_camera_writes() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let mut camera = perspective_camera(0.7, 1);
            camera.zone_layers = 0b1010;
            scope.with_mut(|world| world.add_component(e, camera_from_ffi(camera).unwrap()));
            assert_eq!(get_cam(entity).zone_layers, 0b1010);

            enter_deferred();
            begin_script_overlay();
            camera.zone_layers = 0b0101;
            assert_eq!(acacia_camera3d_set(entity, Some(&camera)), StatusCode::Ok);
            assert_eq!(
                acacia_camera3d_set_culling_mask(entity, 0b10),
                StatusCode::Ok
            );
            assert_eq!(get_cam(entity).zone_layers, 0b0101);
            scope.with_mut(|world| {
                assert_eq!(
                    world
                        .get_component::<acacia_render3d::Camera3D>(e)
                        .unwrap()
                        .zone_layers(),
                    acacia_zone::ZoneLayerMask::new(0b1010)
                )
            });
            end_script_overlay();
            exit_deferred();
            let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
        })
        .expect("no world is bound");
    }

    #[test]
    fn deferred_camera_environment_mask_reads_through_without_changing_the_live_camera() {
    crate::register();
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let data = FfiCamera3D::default();
            assert_eq!(acacia_camera3d_set(entity, Some(&data)), StatusCode::Ok);
            enter_deferred();
            begin_script_overlay();
            let edited = FfiCamera3D {
                environment_effects: acacia_render::EnvironmentEffects::FOG.bits(),
                ..data
            };
            assert_eq!(acacia_camera3d_set(entity, Some(&edited)), StatusCode::Ok);
            assert_eq!(
                get_cam(entity).environment_effects,
                edited.environment_effects
            );
            scope.with_mut(|world| {
                assert_eq!(
                    world
                        .get_component::<acacia_render3d::Camera3D>(entity.into())
                        .unwrap()
                        .environment_effects(),
                    acacia_render::EnvironmentEffects::ALL
                )
            });
            reset_dispatch_state();
        })
        .expect("no world is bound");
    }
