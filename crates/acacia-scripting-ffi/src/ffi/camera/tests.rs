use super::*;

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::FfiVec3;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_render::Camera3D>("Camera3D");
        world
    }

    #[test]
    fn ffi_camera_layout_matches_generated_contract() {
        assert_eq!(std::mem::size_of::<FfiCamera3D>(), 72);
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
        assert_eq!(std::mem::offset_of!(FfiCamera3D, priority), 52);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, target_texture), 56);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, culling_mask), 64);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, enabled), 68);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, projection_type), 69);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, clear_mode), 70);
        assert_eq!(std::mem::offset_of!(FfiCamera3D, render_type), 71);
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
            enabled: 1,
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
            target_texture: 99,
            culling_mask: 0b101,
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
        assert_eq!(out.enabled, 1);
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
        assert_eq!(out.target_texture, 99);
        assert_eq!(out.culling_mask, 0b101);

        clear_world_ptr();
    }

    #[test]
    fn camera_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut cam = FfiCamera3D::default();
        cam.projection_type = FfiProjectionType(255);
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.clear_mode = FfiCameraClearMode(255);
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.render_type = FfiCameraRenderType(255);
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.aspect = 0.0;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.far = cam.near;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.clear_color_a = f32::NAN;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.viewport_x = 0.75;
        cam.viewport_width = 0.5;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

        cam = FfiCamera3D::default();
        cam.enabled = 2;
        assert_eq!(
            unsafe { acacia_camera3d_set(entity, &cam as *const FfiCamera3D) },
            StatusCode::InvalidArgument
        );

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
            .get_component::<acacia_render::Camera3D>(acacia_core::Entity::from(entity))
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

    #[test]
    fn get_main_picks_highest_priority() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        let cam1 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 1,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e1, &cam1) };

        let e2 = acacia_entity_create();
        let cam2 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 10,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e2, &cam2) };

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, e2);

        clear_world_ptr();
    }

    #[test]
    fn get_main_skips_disabled() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        let cam1 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 100,
            enabled: 0,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e1, &cam1) };

        let e2 = acacia_entity_create();
        let cam2 = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority: 1,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        unsafe { acacia_camera3d_set(e2, &cam2) };

        let mut out = FfiEntity(0);
        let status = unsafe { acacia_camera3d_get_main(&mut out as *mut FfiEntity) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, e2);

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
        let entity = acacia_entity_create();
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
            enabled: 1,
            projection_type: FfiProjectionType::ORTHOGRAPHIC,
            ..Default::default()
        }
    }

    #[test]
    fn world_to_screen_z_is_view_depth_in_world_units() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let entity = posed_camera(
            &mut world,
            perspective_camera(1.0, 1),
            glam::Vec3::ZERO,
            glam::Quat::IDENTITY,
        );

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
        clear_world_ptr();
    }

    #[test]
    fn screen_to_world_round_trips_at_world_depth() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let position = glam::Vec3::new(5.0, 1.0, -2.0);
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let entity = posed_camera(&mut world, perspective_camera(1.0, 1), position, rotation);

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
        clear_world_ptr();
    }

    #[test]
    fn screen_to_world_depth_zero_is_the_camera_position() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let position = glam::Vec3::new(7.0, 4.0, 7.0);
        let entity = posed_camera(
            &mut world,
            perspective_camera(1.0, 1),
            position,
            glam::Quat::IDENTITY,
        );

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
        clear_world_ptr();
    }

    #[test]
    fn screen_point_to_ray_center_matches_camera_forward() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let entity = posed_camera(
            &mut world,
            perspective_camera(1.0, 1),
            glam::Vec3::ZERO,
            glam::Quat::IDENTITY,
        );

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
        clear_world_ptr();
    }

    #[test]
    fn screen_point_to_ray_passes_through_projected_point() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let position = glam::Vec3::new(5.0, 1.0, -2.0);
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let entity = posed_camera(&mut world, perspective_camera(1.0, 1), position, rotation);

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
        clear_world_ptr();
    }

    #[test]
    fn orthographic_screen_world_round_trip() {
        let mut world = posed_camera_world();
        set_world_ptr(&mut world as *mut World);
        let entity = posed_camera(
            &mut world,
            ortho_camera(1),
            glam::Vec3::ZERO,
            glam::Quat::IDENTITY,
        );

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
        clear_world_ptr();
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
        clear_world_ptr();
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

    fn reset_dispatch_state() {
        clear_world_ptr();
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn perspective_camera(fov: f32, priority: i32) -> FfiCamera3D {
        FfiCamera3D {
            fov,
            aspect: 16.0 / 9.0,
            orthographic_size: 20.0,
            near: 0.1,
            far: 1000.0,
            priority,
            enabled: 1,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        }
    }

    fn get_cam(entity: FfiEntity) -> FfiCamera3D {
        let mut out = FfiCamera3D::default();
        let status = unsafe { acacia_camera3d_get(entity, &mut out as *mut FfiCamera3D) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    /// Read-your-writes: in deferred mode, `acacia_camera3d_set` then
    /// `acacia_camera3d_get` returns the freshly written value within the same
    /// overlay scope, while the live world stays untouched.
    #[test]
    fn deferred_read_your_writes_fov() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap());

        enter_deferred();
        begin_script_overlay();

        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.2, 1) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_cam(entity).fov, 1.2, "must read its own write");

        // Live component is untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<acacia_render::Camera3D>(e)
            .unwrap()
            .clone();
        let live_ffi = FfiCamera3D::from(live);
        assert_eq!(live_ffi.fov, 0.5, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Field merge: `acacia_camera3d_set_culling_mask` changes only `culling_mask`
    /// and carries every other field from live, so a full getter returns the new
    /// mask while the untouched fields still match the live component.
    #[test]
    fn deferred_culling_mask_write_merges_over_live() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.7, 9)).unwrap());

        enter_deferred();
        begin_script_overlay();

        let status = unsafe { acacia_camera3d_set_culling_mask(entity, 0b1011) };
        assert_eq!(status, StatusCode::Ok);

        let read = get_cam(entity);
        assert_eq!(read.culling_mask, 0b1011, "changed field must read through");
        assert_eq!(read.priority, 9, "untouched priority must match live");
        assert_eq!(read.enabled, 1, "untouched enabled must match live");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending camera write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_camera_sees_snapshot() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap());

        enter_deferred();

        begin_script_overlay();
        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.4, 1) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_cam(entity).fov, 1.4, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_cam(entity).fov,
            0.5,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred camera write is NOT live during the
    /// dispatch scope, but after `flush_domain_commands` the live component
    /// reflects it (the next phase observes the write). The per-script overlay is
    /// also cleared once the scope ends, so no pending write survives the flush.
    #[test]
    fn deferred_camera_write_becomes_live_after_flush() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, camera_from_ffi(perspective_camera(0.5, 1)).unwrap());

        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.3, 1) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_camera(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world
            .get_component::<acacia_render::Camera3D>(e)
            .unwrap()
            .clone();
        assert_eq!(
            FfiCamera3D::from(before).fov,
            0.5,
            "live world must not be mutated before flush"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let after = world
            .get_component::<acacia_render::Camera3D>(e)
            .unwrap()
            .clone();
        assert_eq!(
            FfiCamera3D::from(after).fov,
            1.3,
            "next phase must observe the flushed camera write"
        );

        clear_world_ptr();
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or deferred command.
    #[test]
    fn non_deferred_camera_writes_are_immediate() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        // Deferred is OFF (editor path).

        let status = unsafe {
            acacia_camera3d_set(entity, &perspective_camera(1.1, 3) as *const FfiCamera3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_cam(entity).fov, 1.1);

        let live = world
            .get_component::<acacia_render::Camera3D>(acacia_core::Entity::from(entity))
            .unwrap()
            .clone();
        assert_eq!(
            FfiCamera3D::from(live).fov,
            1.1,
            "live world reflects write immediately"
        );
        assert!(
            crate::domain_commands::take_domain_commands().is_empty(),
            "immediate path must not defer"
        );

        clear_world_ptr();
    }
}
