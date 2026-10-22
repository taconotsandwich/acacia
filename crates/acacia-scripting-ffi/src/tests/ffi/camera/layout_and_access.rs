    #[test]
    fn ffi_camera_layout_matches_generated_contract() {
        assert_eq!(std::mem::size_of::<FfiCamera3D>(), 160);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, fov), 0);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, aspect), 4);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, orthographic_size), 8);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, near), 12);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, far), 16);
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
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_dark_to_light_speed), 68);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_light_to_dark_speed), 72);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_low_percent), 76);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_high_percent), 80);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_sensor_height), 84);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_aperture), 88);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_focus_distance), 92);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_blade_rotation), 96);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, shutter_time), 100);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, iso), 104);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, priority), 108);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, target_texture), 112);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, culling_mask), 120);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, lens_blade_count), 124);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, zone_layers), 128);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, projection_type), 132);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_mode), 133);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, render_type), 134);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_mode), 135);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, environment_effects), 136);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, has_exposure_mode), 137);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, exposure_metering), 138);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, effects), 139);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, renderer_id), 140);
    }

    #[test]
    fn camera_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let cam = FfiCamera3D {
            fov: 1.047,
            aspect: 4.0 / 3.0,
            orthographic_size: 20.0,
            near: 0.1,
            far: 1000.0,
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
            lens_blade_rotation: 15.0,
            shutter_time: 1.0 / 125.0,
            iso: 400.0,
            lens_blade_count: 9,
            exposure_mode: FfiExposureMode::PHYSICAL,
            has_exposure_mode: 1,
            exposure_metering: FfiExposureMetering::SPOT,
            effects: 1,
            target_texture: 99,
            culling_mask: 0b101,
            zone_layers: 0b1010,
            environment_effects: acacia_render::EnvironmentEffects::ALL.bits(),
            renderer_id: [0x33; 16],
        };

        let status = unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.fov, 1.047);
        assert_eq!(out.aspect, 4.0 / 3.0);
        assert_eq!(out.orthographic_size, 20.0);
        assert_eq!(out.near, 0.1);
        assert_eq!(out.far, 1000.0);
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
        assert_eq!(out.lens_blade_rotation, 15.0);
        assert_eq!(out.lens_blade_count, 9);
        assert_eq!(out.shutter_time, 1.0 / 125.0);
        assert_eq!(out.iso, 400.0);
        assert_eq!(out.exposure_mode, FfiExposureMode::PHYSICAL);
        assert_eq!(out.has_exposure_mode, 1);
        assert_eq!(out.exposure_metering, FfiExposureMetering::SPOT);
        assert_eq!(out.effects, 1);
        assert_eq!(out.exposure_min_ev100, -2.0);
        assert_eq!(out.exposure_max_ev100, 16.0);
        assert_eq!(out.exposure_dark_to_light_speed, 2.5);
        assert_eq!(out.exposure_light_to_dark_speed, 0.75);
        assert_eq!(out.exposure_low_percent, 5.0);
        assert_eq!(out.exposure_high_percent, 95.0);
        assert_eq!(out.target_texture, 99);
        assert_eq!(out.culling_mask, 0b101);
        assert_eq!(out.zone_layers, 0b1010);
        assert_eq!(out.renderer_id, [0x33; 16]);
        let camera = world
            .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
            .expect("the set adds the camera");
        assert_eq!(
            camera.renderer.asset(),
            Some(acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(
                [0x33; 16]
            )))
        );

        clear_world_ptr();
    }

    #[test]
    fn camera_unrelated_ffi_write_preserves_authored_exposure() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let authored = acacia_render3d::Camera3D {
            exposure: acacia_render3d::ExposureSettings {
                mode: Some(acacia_render::camera::ExposureMode::Physical),
                ev100: 9.5,
                compensation: 1.25,
                ..acacia_render3d::ExposureSettings::default()
            },
            ..acacia_render3d::Camera3D::default()
        };
        world.add_component(e, authored);

        let mut ffi = FfiCamera3D::default();
        assert_eq!(
            unsafe { acacia_camera3d_get(entity, &mut ffi as *mut FfiCamera3D) },
            StatusCode::Ok
        );
        ffi.priority = 12;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &ffi as *const FfiCamera3D) },
            StatusCode::Ok
        );

        let camera = world
            .get_component::<acacia_render3d::Camera3D>(e)
            .unwrap();
        assert_eq!(camera.priority, 12);
        assert_eq!(
            camera.exposure.mode,
            Some(acacia_render::camera::ExposureMode::Physical)
        );
        assert_eq!(camera.exposure.ev100, 9.5);
        assert_eq!(camera.exposure.compensation, 1.25);

        clear_world_ptr();
    }

    #[test]
    fn camera_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let cam = FfiCamera3D {
            projection_type: FfiProjectionType(255),
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            clear_mode: FfiCameraClearMode(255),
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            render_type: FfiCameraRenderType(255),
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            aspect: 0.0,
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let default_camera = FfiCamera3D::default();
        let cam = FfiCamera3D {
            far: default_camera.near,
            ..default_camera
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            clear_color_a: f32::NAN,
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            exposure_ev100: f32::NAN,
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            exposure_compensation: f32::INFINITY,
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        let cam = FfiCamera3D {
            viewport_x: 0.75,
            viewport_width: 0.5,
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn camera_set_accepts_negative_exposure_ev100() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let cam = FfiCamera3D {
            exposure_ev100: -3.0,
            ..FfiCamera3D::default()
        };
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::Ok
        );

        let camera = world
            .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(camera.exposure.ev100, -3.0);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_no_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn culling_mask_accessors_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_camera3d_set_culling_mask(entity, 0b1010) };
        assert_eq!(status, StatusCode::Ok);

        let mask = unsafe { acacia_camera3d_get_culling_mask(entity) };
        assert_eq!(mask, 0b1010);

        let camera = world
            .get_component::<acacia_render3d::Camera3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(camera.culling_mask, 0b1010);

        clear_world_ptr();
    }

    #[test]
    fn camera_overlay_stack_round_trips() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let base = acacia_entity_create();
        let base_cam = FfiCamera3D {
            render_type: FfiCameraRenderType::BASE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(base, &base_cam) };

        let overlay = acacia_entity_create();
        let overlay_cam = FfiCamera3D {
            render_type: FfiCameraRenderType::OVERLAY,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(overlay, &overlay_cam) };

        let status = acacia_camera3d_add_overlay(base, overlay);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_camera3d_get_overlay_count(base), 1);

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_overlay(base, 0, &mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, overlay);

        let status = acacia_camera3d_remove_overlay(base, overlay);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_camera3d_get_overlay_count(base), 0);

        clear_world_ptr();
    }

    #[test]
    fn camera_overlay_stack_rejects_non_overlay_camera() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let base = acacia_entity_create();
        let base_cam = FfiCamera3D {
            render_type: FfiCameraRenderType::BASE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(base, &base_cam) };

        let invalid_overlay = acacia_entity_create();
        unsafe { acacia_camera3d_set(invalid_overlay, &base_cam) };

        let status = acacia_camera3d_add_overlay(base, invalid_overlay);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_camera3d_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn camera_get_no_world() {
        clear_world_ptr();
        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(FfiEntity(1), &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_main_null_ptr() {
        let status = unsafe { acacia_camera3d_get_main(std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn get_main_no_world() {
        clear_world_ptr();
        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_main_no_cameras() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    /// A camera the renderer could draw with: it carries a world transform.
    fn spawn_camera(world: &mut World, priority: i32, enabled: u8) -> FfiEntity {
        let entity = acacia_entity_create();
        let camera = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(entity, &camera) };
        world.set_component_enabled::<acacia_render3d::Camera3D>(entity.into(), enabled != 0);
        world.add_component(
            acacia_core::Entity::from(entity),
            acacia_ecs::GlobalTransform3D::identity(),
        );
        entity
    }

    fn main_camera() -> FfiEntity {
        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    #[test]
    fn get_main_picks_highest_priority() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        spawn_camera(&mut world, 1, 1);
        let high = spawn_camera(&mut world, 10, 1);

        assert_eq!(main_camera(), high);

        clear_world_ptr();
    }

    #[test]
    fn get_main_skips_disabled() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        spawn_camera(&mut world, 100, 0);
        let enabled = spawn_camera(&mut world, 1, 1);

        assert_eq!(main_camera(), enabled);

        clear_world_ptr();
    }

    #[test]
    fn get_main_skips_inactive() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let inactive = spawn_camera(&mut world, 100, 1);
        world.set_active(acacia_core::Entity::from(inactive), false);
        let active = spawn_camera(&mut world, 1, 1);

        assert_eq!(main_camera(), active);

        clear_world_ptr();
    }

    #[test]
    fn world_to_screen_null_ptrs() {
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                FfiEntity(1),
                std::ptr::null(),
                800.0,
                600.0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn world_to_screen_no_world() {
        clear_world_ptr();
        let wp = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_world_to_screen(
                FfiEntity(1),
                &wp as *const FfiVec3,
                800.0,
                600.0,
                &mut out as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn screen_to_world_null_ptrs() {
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                FfiEntity(1),
                std::ptr::null(),
                800.0,
                600.0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn screen_to_world_no_world() {
        clear_world_ptr();
        let sp = FfiVec3 {
            x: 400.0,
            y: 300.0,
            z: 0.5,
        };
        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_camera3d_screen_to_world(
                FfiEntity(1),
                &sp as *const FfiVec3,
                800.0,
                600.0,
                &mut out as *mut FfiVec3,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Picking ray + world-units depth semantics ---


#[test]
fn camera_environment_masks_round_trip_and_reject_unknown_bits_atomically() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    let entity = acacia_entity_create();
    for bits in 0..=acacia_render::EnvironmentEffects::ALL.bits() {
        let data = FfiCamera3D { environment_effects: bits, ..FfiCamera3D::default() };
        assert_eq!(unsafe { acacia_camera3d_set(entity, &data) }, StatusCode::Ok);
        assert_eq!(get_cam(entity).environment_effects, bits);
        assert_eq!(world.get_component::<acacia_render3d::Camera3D>(entity.into()).unwrap().environment_effects.bits(), bits);
    }
    for bits in [16, 128, 255] {
        let data = FfiCamera3D { environment_effects: bits, priority: 123, ..FfiCamera3D::default() };
        assert_eq!(unsafe { acacia_camera3d_set(entity, &data) }, StatusCode::InvalidArgument);
        let unchanged = get_cam(entity);
        assert_eq!(unchanged.environment_effects, acacia_render::EnvironmentEffects::ALL.bits());
        assert_eq!(unchanged.priority, 0);
    }
    clear_world_ptr();
}
