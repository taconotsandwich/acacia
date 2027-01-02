use acacia_core::engine::EntityBits;

    #[test]
    fn ffi_camera_layout_matches_generated_contract() {
        crate::register();
        assert_eq!(std::mem::size_of::<FfiCamera3D>(), 200);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_field_of_view), 0);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, aspect), 4);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, orthographic_size), 8);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_near_clip), 12);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_far_clip), 16);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_r), 20);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_g), 24);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_b), 28);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_color_a), 32);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_x), 36);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_y), 40);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_width), 44);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, viewport_height), 48);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_ev100), 52);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_compensation), 56);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_min_ev100), 60);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_max_ev100), 64);
        assert_eq!(
            std::mem::offset_of!(FfiCamera3D, exposure_dark_to_light_speed),
            68
        );
        assert_eq!(
            std::mem::offset_of!(FfiCamera3D, exposure_light_to_dark_speed),
            72
        );
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_low_percent), 76);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_high_percent), 80);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_sensor_height), 84);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_aperture), 88);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_focus_distance), 92);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_blade_rotation), 96);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_blade_curvature), 100);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, shutter_time), 104);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, iso), 108);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, priority), 112);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, target_texture), 120);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, zone_anchor), 152);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, culling_mask), 160);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_blade_count), 164);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, zone_layers), 168);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, projection_type), 172);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_mode), 173);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, render_type), 174);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_mode), 175);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, environment_effects), 176);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, has_exposure_mode), 177);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_metering), 178);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, renderer_id), 179);
    }

    #[test]
    fn camera_round_trip() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            let cam = FfiCamera3D {
                lens_field_of_view: 1.047,
                aspect: 4.0 / 3.0,
                orthographic_size: 20.0,
                lens_near_clip: 0.1,
                lens_far_clip: 1000.0,
                priority: 5,
                projection_type: FfiProjectionType::PERSPECTIVE,
                clear_mode: FfiCameraClearMode::SOLID_COLOR,
                render_type: FfiCameraRenderType::OVERLAY,
                clear_color_r: 0.1,
                clear_color_g: 0.2,
                clear_color_b: 0.3,
                clear_color_a: 1.0,
                viewport_x: 0.25,
                viewport_y: 0.0,
                viewport_width: 0.5,
                viewport_height: 1.0,
                exposure_ev100: 7.25,
                exposure_compensation: -1.5,
                exposure_min_ev100: -2.0,
                exposure_max_ev100: 16.0,
                exposure_dark_to_light_speed: 2.5,
                exposure_light_to_dark_speed: 0.75,
                exposure_low_percent: 5.0,
                exposure_high_percent: 95.0,
                lens_sensor_height: 18.66,
                lens_aperture: 1.4,
                lens_focus_distance: 3.5,
                lens_blade_rotation: 0.25,
                lens_blade_curvature: 0.5,
                shutter_time: 1.0 / 125.0,
                iso: 400.0,
                lens_blade_count: 9,
                exposure_mode: FfiExposureMode::PHYSICAL,
                has_exposure_mode: 1,
                exposure_metering: FfiExposureMetering::SPOT,
                target_texture: acacia_scripting_core::types::FfiTextureRef::from(
                    acacia_core::engine::texture_ref_from_parts(
                        acacia_core::engine::TextureRefParts::RuntimeRenderTexture(99),
                    ),
                ),
                zone_anchor: FfiEntity::from(acacia_core::Entity::new(9, 2)),
                culling_mask: 0b101,
                zone_layers: 0b1010,
                environment_effects: acacia_render::EnvironmentEffects::ALL.bits(),
                renderer_id: [0x33; 16],
            };

            let status = acacia_camera3d_set(entity, Some(&cam));
            assert_eq!(status, StatusCode::Ok);

            let out = get_cam(entity);
            assert_eq!(out.lens_field_of_view, 1.047);
            assert_eq!(out.aspect, 4.0 / 3.0);
            assert_eq!(out.orthographic_size, 20.0);
            assert_eq!(out.lens_near_clip, 0.1);
            assert_eq!(out.lens_far_clip, 1000.0);
            assert_eq!(out.priority, 5);
            assert_eq!(out.projection_type, FfiProjectionType::PERSPECTIVE);
            assert_eq!(out.clear_mode, FfiCameraClearMode::SOLID_COLOR);
            assert_eq!(out.render_type, FfiCameraRenderType::OVERLAY);
            assert_eq!(out.clear_color_r, 0.1);
            assert_eq!(out.clear_color_g, 0.2);
            assert_eq!(out.clear_color_b, 0.3);
            assert_eq!(out.clear_color_a, 1.0);
            assert_eq!(out.viewport_x, 0.25);
            assert_eq!(out.viewport_y, 0.0);
            assert_eq!(out.viewport_width, 0.5);
            assert_eq!(out.viewport_height, 1.0);
            assert_eq!(out.exposure_ev100, 7.25);
            assert_eq!(out.exposure_compensation, -1.5);
            assert_eq!(out.lens_sensor_height, 18.66);
            assert_eq!(out.lens_aperture, 1.4);
            assert_eq!(out.lens_focus_distance, 3.5);
            assert_eq!(out.lens_blade_rotation, 0.25);
            assert_eq!(out.lens_blade_curvature, 0.5);
            assert_eq!(out.lens_blade_count, 9);
            assert_eq!(out.shutter_time, 1.0 / 125.0);
            assert_eq!(out.iso, 400.0);
            assert_eq!(out.exposure_mode, FfiExposureMode::PHYSICAL);
            assert_eq!(out.has_exposure_mode, 1);
            assert_eq!(out.exposure_metering, FfiExposureMetering::SPOT);
            assert_eq!(out.exposure_min_ev100, -2.0);
            assert_eq!(out.exposure_max_ev100, 16.0);
            assert_eq!(out.exposure_dark_to_light_speed, 2.5);
            assert_eq!(out.exposure_light_to_dark_speed, 0.75);
            assert_eq!(out.exposure_low_percent, 5.0);
            assert_eq!(out.exposure_high_percent, 95.0);
            assert_eq!(
                out.target_texture,
                acacia_scripting_core::types::FfiTextureRef::from(
                    acacia_core::engine::texture_ref_from_parts(
                        acacia_core::engine::TextureRefParts::RuntimeRenderTexture(99),
                    )
                )
            );
            assert_eq!(out.zone_anchor, FfiEntity::from(acacia_core::Entity::new(9, 2)));
            assert_eq!(out.culling_mask, 0b101);
            assert_eq!(out.zone_layers, 0b1010);
            assert_eq!(out.renderer_id, [0x33; 16]);
            scope.with_mut(|world| {
                let camera = world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .expect("the set adds the camera");
                assert_eq!(camera.zone_anchor(), Some(acacia_core::Entity::new(9, 2)));
                assert_eq!(
                    camera.renderer(),
                    acacia_core::AssetRef::new(acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(
                        [0x33; 16]
                    )))
                );
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_unrelated_ffi_write_preserves_authored_exposure() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let authored = acacia_render3d::Camera3D::default()
                .with_exposure(
                    acacia_render3d::ExposureSettings::default()
                        .with_mode(Some(acacia_render::camera::ExposureMode::Physical))
                        .with_ev100(9.5)
                        .with_compensation(1.25),
                )
                .unwrap();
            scope.with_mut(|world| world.add_component(e, authored));

            let mut ffi = get_cam(entity);
            ffi.priority = 12;
            assert_eq!(acacia_camera3d_set(entity, Some(&ffi)), StatusCode::Ok);

            scope.with_mut(|world| {
                let camera = world.get_component::<acacia_render3d::Camera3D>(e).unwrap();
                assert_eq!(camera.priority(), 12);
                assert_eq!(
                    camera.exposure().mode,
                    Some(acacia_render::camera::ExposureMode::Physical)
                );
                assert_eq!(camera.exposure().ev100, 9.5);
                assert_eq!(camera.exposure().compensation, 1.25);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_set_rejects_invalid_ffi_values() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let cam = FfiCamera3D {
                projection_type: FfiProjectionType(255),
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                clear_mode: FfiCameraClearMode(255),
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                render_type: FfiCameraRenderType(255),
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                aspect: 0.0,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_rendering_ffi::acacia_rendering_last_error(),
                acacia_render3d::Camera3DError::AspectOutOfRange as u8
            );
            assert_eq!(acacia_camera3d_set(entity, Some(&FfiCamera3D::default())), StatusCode::Ok);
            assert_eq!(acacia_rendering_ffi::acacia_rendering_last_error(), u8::MAX);

            let cam = FfiCamera3D {
                viewport_x: 0.5,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_rendering_ffi::acacia_rendering_last_error(),
                acacia_render3d::Camera3DError::ViewportOutOfRange as u8
            );

            let default_camera = FfiCamera3D::default();
            let cam = FfiCamera3D {
                lens_far_clip: default_camera.lens_near_clip,
                ..default_camera
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                clear_color_a: f32::NAN,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                exposure_ev100: f32::NAN,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                exposure_compensation: f32::INFINITY,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );

            let cam = FfiCamera3D {
                viewport_x: 0.75,
                viewport_width: 0.5,
                ..FfiCamera3D::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&cam)),
                StatusCode::InvalidArgument
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_set_accepts_negative_exposure_ev100() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let cam = FfiCamera3D {
                exposure_ev100: -3.0,
                ..FfiCamera3D::default()
            };
            assert_eq!(acacia_camera3d_set(entity, Some(&cam)), StatusCode::Ok);

            scope.with_mut(|world| {
                let camera = world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .unwrap();
                assert_eq!(camera.exposure().ev100, -3.0);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_get_no_component() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let (status, _) = out_value(|out| acacia_camera3d_get(entity, out));
            assert_eq!(status, StatusCode::ComponentNotFound);
        })
        .expect("no world is bound");
    }

    #[test]
    fn culling_mask_accessors_round_trip() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let status = acacia_camera3d_set_culling_mask(entity, 0b1010);
            assert_eq!(status, StatusCode::Ok);

            let mask = acacia_camera3d_get_culling_mask(entity);
            assert_eq!(mask, 0b1010);

            scope.with_mut(|world| {
                let camera = world
                    .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
                    .unwrap();
                assert_eq!(camera.culling_mask(), acacia_app::RenderLayerMask::new(0b1010));
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_overlay_stack_round_trips() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let base = acacia_entity_create();
            let base_cam = FfiCamera3D {
                render_type: FfiCameraRenderType::BASE,
                ..Default::default()
            };
            acacia_camera3d_set(base, Some(&base_cam));

            let overlay = acacia_entity_create();
            let overlay_cam = FfiCamera3D {
                render_type: FfiCameraRenderType::OVERLAY,
                ..Default::default()
            };
            acacia_camera3d_set(overlay, Some(&overlay_cam));

            let status = acacia_camera3d_add_overlay(base, overlay);
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(acacia_camera3d_get_overlay_count(base), 1);

            let mut out = FfiEntity(u64::MAX);
            let status = acacia_camera3d_get_overlay(base, 0, Out::from(&mut out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out, overlay);

            let status = acacia_camera3d_remove_overlay(base, overlay);
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(acacia_camera3d_get_overlay_count(base), 0);
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_overlay_stack_rejects_non_overlay_camera() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let base = acacia_entity_create();
            let base_cam = FfiCamera3D {
                render_type: FfiCameraRenderType::BASE,
                ..Default::default()
            };
            acacia_camera3d_set(base, Some(&base_cam));

            let invalid_overlay = acacia_entity_create();
            acacia_camera3d_set(invalid_overlay, Some(&base_cam));

            let status = acacia_camera3d_add_overlay(base, invalid_overlay);
            assert_eq!(status, StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_get_null_ptr() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let status = acacia_camera3d_get(entity, Out::null());
            assert_eq!(status, StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_get_dead_entity() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

            let (status, _) = out_value(|out| acacia_camera3d_get(entity, out));
            assert_eq!(status, StatusCode::EntityDead);
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_get_no_world() {
    crate::register();
        let (status, _) = out_value(|out| acacia_camera3d_get(FfiEntity(1), out));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn world_to_screen_null_ptrs() {
    crate::register();
        let status = acacia_camera3d_world_to_screen(FfiEntity(1), None, 800.0, 600.0, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn world_to_screen_no_world() {
    crate::register();
        let wp = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut out = FfiVec3::from(glam::Vec3::NAN);
        let status = acacia_camera3d_world_to_screen(
            FfiEntity(1),
            Some(&wp),
            800.0,
            600.0,
            Out::from(&mut out),
        );
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn screen_to_world_null_ptrs() {
    crate::register();
        let status = acacia_camera3d_screen_to_world(FfiEntity(1), None, 800.0, 600.0, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn screen_to_world_no_world() {
    crate::register();
        let sp = FfiVec3 {
            x: 400.0,
            y: 300.0,
            z: 0.5,
        };
        let mut out = FfiVec3::from(glam::Vec3::NAN);
        let status = acacia_camera3d_screen_to_world(
            FfiEntity(1),
            Some(&sp),
            800.0,
            600.0,
            Out::from(&mut out),
        );
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Picking ray + world-units depth semantics ---

    #[test]
    fn camera_environment_masks_round_trip_and_reject_unknown_bits_atomically() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            for bits in 0..=acacia_render::EnvironmentEffects::ALL.bits() {
                let data = FfiCamera3D {
                    environment_effects: bits,
                    ..FfiCamera3D::default()
                };
                assert_eq!(acacia_camera3d_set(entity, Some(&data)), StatusCode::Ok);
                assert_eq!(get_cam(entity).environment_effects, bits);
                scope.with_mut(|world| {
                    assert_eq!(
                        world
                            .get_component::<acacia_render3d::Camera3D>(entity.into())
                            .unwrap()
                            .environment_effects()
                            .bits(),
                        bits
                    );
                });
            }
            for bits in [16, 128, 255] {
                let data = FfiCamera3D {
                    environment_effects: bits,
                    priority: 123,
                    ..FfiCamera3D::default()
                };
                assert_eq!(
                    acacia_camera3d_set(entity, Some(&data)),
                    StatusCode::InvalidArgument
                );
                let unchanged = get_cam(entity);
                assert_eq!(
                    unchanged.environment_effects,
                    acacia_render::EnvironmentEffects::ALL.bits()
                );
                assert_eq!(unchanged.priority, 0);
            }
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_3d_target_texture_accepts_render_and_asset_and_refuses_bad_kinds_and_r32float() {
        use acacia_core::AssetId;
        use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
        use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };
        use acacia_scripting_core::types::FfiTextureRef;
        use acacia_scripting_ffi::domain_commands::{flush_domain_commands, take_domain_commands};

        crate::register();
        exit_deferred();
        let _ = take_domain_commands();
        end_script_overlay();

        let mut world = setup_world();
        let mut targets = RuntimeRenderTextureRegistry::new();
        let color = targets.create(16, 16, TextureFormat::Rgba8UnormSrgb).unwrap();
        let r32 = targets.create(16, 16, TextureFormat::R32Float).unwrap();
        world.insert_resource(targets);

        let render_parts = TextureRefParts::RuntimeRenderTexture(color.value());
        let render_ref = FfiTextureRef::from(texture_ref_from_parts(render_parts));
        let asset_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new())));
        let image_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::Texture(AssetId::new())));
        let runtime_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(9)));
        let r32_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(r32.value())));

        let mut created = FfiEntity(0);
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            created = entity;
            let mut cam = FfiCamera3D {
                target_texture: render_ref,
                ..Default::default()
            };
            assert_eq!(acacia_camera3d_set(entity, Some(&cam)), StatusCode::Ok);
            assert_eq!(get_cam(entity).target_texture, render_ref);

            cam.target_texture = asset_ref;
            assert_eq!(acacia_camera3d_set(entity, Some(&cam)), StatusCode::Ok);
            assert_eq!(get_cam(entity).target_texture, asset_ref);

            for bad in [
                image_ref,
                runtime_ref,
                FfiTextureRef {
                    kind: 99,
                    ..FfiTextureRef::default()
                },
            ] {
                let bad_cam = FfiCamera3D {
                    target_texture: bad,
                    ..Default::default()
                };
                assert_eq!(acacia_camera3d_set(entity, Some(&bad_cam)), StatusCode::InvalidArgument);
                assert_eq!(get_cam(entity).target_texture, asset_ref);
            }

            let r32_cam = FfiCamera3D {
                target_texture: r32_ref,
                ..Default::default()
            };
            assert_eq!(acacia_camera3d_set(entity, Some(&r32_cam)), StatusCode::Unsupported);
            assert_eq!(get_cam(entity).target_texture, asset_ref);

            enter_deferred();
            begin_script_overlay();
            assert_eq!(acacia_camera3d_set(entity, Some(&r32_cam)), StatusCode::Unsupported);
            let image_cam = FfiCamera3D {
                target_texture: image_ref,
                ..Default::default()
            };
            assert_eq!(
                acacia_camera3d_set(entity, Some(&image_cam)),
                StatusCode::InvalidArgument
            );
            assert_eq!(get_cam(entity).target_texture, asset_ref);
            assert!(take_domain_commands().is_empty());

            let clear_cam = FfiCamera3D {
                target_texture: FfiTextureRef::default(),
                ..Default::default()
            };
            assert_eq!(acacia_camera3d_set(entity, Some(&clear_cam)), StatusCode::Ok);
            assert_eq!(get_cam(entity).target_texture, FfiTextureRef::default());
            end_script_overlay();
            exit_deferred();
        })
        .expect("no world is bound");
        flush_domain_commands(&mut world);
        assert_eq!(
            world
                .get_component::<acacia_render3d::Camera3D>(created.into())
                .unwrap()
                .target_texture(),
            acacia_core::TextureRef::nil()
        );
    }
