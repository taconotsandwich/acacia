fn posed_camera_world() -> World {
    let mut world = setup_world();
    world.register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
    world
}

fn posed_camera(world: &mut World, cam: FfiCamera3D, position: glam::Vec3, rotation: glam::Quat) -> FfiEntity {
    let entity = cross_world(world, (|| acacia_entity_create()) as fn() -> _);
    let e = acacia_core::Entity::from(entity);
    world.add_component(e, camera_from_ffi(cam).unwrap());
    world.add_component(
        e,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rotation.to_script())
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    entity
}

fn world_to_screen(entity: FfiEntity, point: FfiVec3) -> FfiVec3 {
    let mut screen = FfiVec3::from(glam::Vec3::NAN);
    let status = acacia_camera3d_world_to_screen(entity, Some(&point), 1600.0, 900.0, Out::from(&mut screen));
    assert_eq!(status, StatusCode::Ok);
    screen
}

fn screen_to_world(entity: FfiEntity, point: FfiVec3) -> FfiVec3 {
    let mut world_point = FfiVec3::from(glam::Vec3::NAN);
    let status = acacia_camera3d_screen_to_world(entity, Some(&point), 1600.0, 900.0, Out::from(&mut world_point));
    assert_eq!(status, StatusCode::Ok);
    world_point
}

fn screen_point_to_ray(entity: FfiEntity, x: f32, y: f32) -> (FfiVec3, FfiVec3) {
    let mut origin = FfiVec3::from(glam::Vec3::NAN);
    let mut dir = FfiVec3::from(glam::Vec3::NAN);
    let status =
        acacia_camera3d_screen_point_to_ray(entity, x, y, 1600.0, 900.0, Out::from(&mut origin), Out::from(&mut dir));
    assert_eq!(status, StatusCode::Ok);
    (origin, dir)
}

fn ortho_camera(priority: i32) -> FfiCamera3D {
    FfiCamera3D {
        lens_field_of_view: 1.0,
        aspect: 16.0 / 9.0,
        orthographic_size: 20.0,
        lens_near_clip: 0.1,
        lens_far_clip: 1000.0,
        priority,
        projection_type: FfiProjectionType::ORTHOGRAPHIC,
        ..Default::default()
    }
}

#[test]
fn world_to_screen_z_is_view_depth_in_world_units() {
    crate::register();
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
        let screen = world_to_screen(entity, wp);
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
    crate::register();
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let position = glam::Vec3::new(5.0, 1.0, -2.0);
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let entity = scope.with_mut(|world| posed_camera(world, perspective_camera(1.0, 1), position, rotation));

        let forward = rotation * glam::Vec3::Z;
        let p = position + forward * 12.0 + glam::Vec3::Y * 1.5;

        let wp = FfiVec3 { x: p.x, y: p.y, z: p.z };
        let screen = world_to_screen(entity, wp);
        // The up-offset is perpendicular to forward, so depth is exactly 12.
        assert!((screen.z - 12.0).abs() < 1e-3, "depth = {}, want 12.0", screen.z);

        let back = screen_to_world(entity, screen);
        assert!(
            (back.x - p.x).abs() < 1e-2 && (back.y - p.y).abs() < 1e-2 && (back.z - p.z).abs() < 1e-2,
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
    crate::register();
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let position = glam::Vec3::new(7.0, 4.0, 7.0);
        let entity =
            scope.with_mut(|world| posed_camera(world, perspective_camera(1.0, 1), position, glam::Quat::IDENTITY));

        let sp = FfiVec3 {
            x: 800.0,
            y: 450.0,
            z: 0.0,
        };
        let back = screen_to_world(entity, sp);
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
    crate::register();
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

        let (origin, dir) = screen_point_to_ray(entity, 800.0, 450.0);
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
    crate::register();
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let position = glam::Vec3::new(5.0, 1.0, -2.0);
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let entity = scope.with_mut(|world| posed_camera(world, perspective_camera(1.0, 1), position, rotation));

        let forward = rotation * glam::Vec3::Z;
        let right = rotation * glam::Vec3::X;
        let p = position + forward * 9.0 + right * 2.0 - glam::Vec3::Y * 1.0;

        let wp = FfiVec3 { x: p.x, y: p.y, z: p.z };
        let screen = world_to_screen(entity, wp);

        let (origin, dir) = screen_point_to_ray(entity, screen.x, screen.y);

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
    crate::register();
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let entity =
            scope.with_mut(|world| posed_camera(world, ortho_camera(1), glam::Vec3::ZERO, glam::Quat::IDENTITY));

        let wp = FfiVec3 {
            x: 3.0,
            y: -2.0,
            z: 25.0,
        };
        let screen = world_to_screen(entity, wp);
        assert!((screen.z - 25.0).abs() < 1e-3, "ortho depth = {}, want 25.0", screen.z);

        let back = screen_to_world(entity, screen);
        assert!(
            (back.x - 3.0).abs() < 1e-2 && (back.y + 2.0).abs() < 1e-2 && (back.z - 25.0).abs() < 1e-2,
            "ortho round trip <{}, {}, {}> != <3, -2, 25>",
            back.x,
            back.y,
            back.z
        );

        // Orthographic pixel rays are parallel to the camera forward axis.
        let (_, dir) = screen_point_to_ray(entity, 200.0, 100.0);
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
    crate::register();
    let status =
        acacia_camera3d_screen_point_to_ray(FfiEntity(1), 400.0, 300.0, 800.0, 600.0, Out::null(), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn screen_point_to_ray_no_world() {
    crate::register();
    let mut origin = FfiVec3::from(glam::Vec3::NAN);
    let mut dir = FfiVec3::from(glam::Vec3::NAN);
    let status = acacia_camera3d_screen_point_to_ray(
        FfiEntity(1),
        400.0,
        300.0,
        800.0,
        600.0,
        Out::from(&mut origin),
        Out::from(&mut dir),
    );
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn orthographic_conversion_preserves_right_extent_and_aspect() {
    let mut ffi = ortho_camera(1);
    ffi.aspect = 2.0;
    ffi.orthographic_size = 4.0;
    let cam = camera_from_ffi(ffi).expect("valid orthographic camera");
    match cam.projection_type() {
        acacia_render3d::ProjectionType::Orthographic { right, .. } => {
            assert_eq!(right, 4.0);
        }
        other => panic!("expected orthographic projection, got {other:?}"),
    }
    let back = FfiCamera3D::from(&cam);
    assert!((back.aspect - 2.0).abs() < 1e-6);
}

#[test]
fn orthographic_camera_round_trips_orthographic_size() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut ffi = ortho_camera(1);
        ffi.aspect = 2.0;
        ffi.orthographic_size = 4.0;
        assert_eq!(acacia_camera3d_set(entity, Some(&ffi)), StatusCode::Ok);
        let back = get_cam(entity);
        assert!((back.orthographic_size - 4.0).abs() < 1e-6);
        assert!((back.aspect - 2.0).abs() < 1e-6);
    })
    .expect("no world is bound");
}

/// The lens holds the field of view whatever the projection, so an
/// orthographic camera reads back the one it was written with, and keeps it
/// when it turns perspective again.
#[test]
fn orthographic_camera_keeps_its_lens_field_of_view() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut ffi = ortho_camera(1);
        ffi.lens_field_of_view = 1.25;
        assert_eq!(acacia_camera3d_set(entity, Some(&ffi)), StatusCode::Ok);
        let mut back = get_cam(entity);
        assert_eq!(back.lens_field_of_view, 1.25);

        back.projection_type = FfiProjectionType::PERSPECTIVE;
        assert_eq!(acacia_camera3d_set(entity, Some(&back)), StatusCode::Ok);
        assert_eq!(get_cam(entity).lens_field_of_view, 1.25);
    })
    .expect("no world is bound");
}

#[test]
fn orthographic_camera_rejects_an_invalid_lens_field_of_view() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut ffi = ortho_camera(1);
        ffi.lens_field_of_view = 0.0;
        assert_eq!(acacia_camera3d_set(entity, Some(&ffi)), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn screen_point_to_ray_rejects_degenerate_far_w() {
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let mut cam = perspective_camera(1.0, 1);
        cam.lens_near_clip = 1.0;
        cam.lens_far_clip = 2_000_000.0;
        let entity = scope.with_mut(|world| posed_camera(world, cam, glam::Vec3::ZERO, glam::Quat::IDENTITY));
        let mut origin = FfiVec3::from(glam::Vec3::ZERO);
        let mut dir = FfiVec3::from(glam::Vec3::ZERO);
        let status = acacia_camera3d_screen_point_to_ray(
            entity,
            800.0,
            450.0,
            1600.0,
            900.0,
            Out::from(&mut origin),
            Out::from(&mut dir),
        );
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(peek_last_error(), "degenerate projection");
    })
    .expect("no world is bound");
}

#[test]
fn screen_to_world_rejects_nearly_parallel_grazing_ray() {
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let mut cam = perspective_camera(3.12, 1);
        cam.aspect = 20_000.0;
        cam.lens_near_clip = 10.0;
        cam.lens_far_clip = 10.001;
        let entity = scope.with_mut(|world| posed_camera(world, cam, glam::Vec3::ZERO, glam::Quat::IDENTITY));
        let mut out = FfiVec3::from(glam::Vec3::ZERO);
        let screen = FfiVec3 {
            x: 0.0,
            y: 450.0,
            z: 5.0,
        };
        let status = acacia_camera3d_screen_to_world(entity, Some(&screen), 1600.0, 900.0, Out::from(&mut out));
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(peek_last_error(), "picking ray is parallel to the camera plane");
    })
    .expect("no world is bound");
}

/// A camera whose rig moved since propagation projects from where the rig is
/// now.
#[test]
fn projection_follows_a_rig_moved_since_propagation() {
    use acacia_ecs::{Children, Parent, Transform3D};
    use glam::Vec3;

    let mut world = posed_camera_world();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let at = |x, y| Transform3D::identity().with_local_position(Vector3::new(x, y, 0.0));
    let rig = world.spawn();
    world.add_component(rig, at(1.0, 0.0));
    let camera = world.spawn();
    world.add_component(camera, at(0.0, 2.0));
    world.add_component(camera, camera_from_ffi(ortho_camera(1)).unwrap());
    world.set_parent(camera, rig);
    world.propagate_transforms_3d();
    let entity = FfiEntity::from(camera);
    let project = |world: &mut World| {
        enter_world(world, |_| {
            let screen = world_to_screen(entity, Vec3::new(6.0, 3.0, 5.0).into());
            let point = screen_to_world(entity, screen);
            let (origin, _) = screen_point_to_ray(entity, 800.0, 450.0);
            [screen, point, origin].map(|value| Vec3::new(value.x, value.y, value.z))
        })
        .expect("no world is bound")
    };
    let before = project(&mut world);

    *world.get_component_mut::<Transform3D>(rig).unwrap() = at(5.0, 0.0);

    let moved = project(&mut world);
    assert!((moved[1] - Vec3::new(6.0, 3.0, 5.0)).length() < 1e-3, "{moved:?}");
    assert!((moved[2] - Vec3::new(5.0, 2.0, moved[2].z)).length() < 1e-3, "{moved:?}");
    world.propagate_transforms_3d();
    let propagated = project(&mut world);
    assert_eq!(moved, propagated);
    assert_ne!(moved[0], before[0]);
    assert_ne!(moved[2], before[2]);
}

#[test]
fn projection_and_view_matrix_exports_match_rust_and_deferred_overlay() {
    crate::register();
    let mut world = posed_camera_world();
    enter_world(&mut world, |scope| {
        let pos = glam::Vec3::new(4.0, 2.0, -3.0);
        let rot = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        let ffi_cam = perspective_camera(1.0, 1);
        let entity = scope.with_mut(|world| posed_camera(world, ffi_cam, pos, rot));

        let mut proj = [0.0f32; 16];
        let mut view = [0.0f32; 16];
        assert_eq!(
            // SAFETY: `proj` provides 16 writable `f32` elements.
            unsafe { acacia_camera3d_get_projection_matrix(entity, proj.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `view` provides 16 writable `f32` elements.
            unsafe { acacia_camera3d_get_view_matrix(entity, view.as_mut_ptr()) },
            StatusCode::Ok
        );

        let expected_cam = camera_from_ffi(ffi_cam).unwrap();
        let expected_tx = acacia_ecs::Transform3D::identity()
            .with_local_position(pos.to_script())
            .with_local_rotation(rot.to_script())
            .to_world();
        assert_eq!(proj, expected_cam.projection_matrix().to_glam().to_cols_array());
        assert_eq!(view, expected_cam.view_matrix(&expected_tx).to_glam().to_cols_array());

        // Null output pointer rejected.
        assert_eq!(
            // SAFETY: null pointer is explicitly rejected before any dereference.
            unsafe { acacia_camera3d_get_projection_matrix(entity, std::ptr::null_mut()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: null pointer is explicitly rejected before any dereference.
            unsafe { acacia_camera3d_get_view_matrix(entity, std::ptr::null_mut()) },
            StatusCode::InvalidArgument
        );

        // Deferred write reflected immediately through overlay.
        begin_script_overlay();
        enter_deferred();
        let mut updated = ortho_camera(1);
        updated.orthographic_size = 12.0;
        assert_eq!(acacia_camera3d_set(entity, Some(&updated)), StatusCode::Ok);
        let mut deferred_proj = [0.0f32; 16];
        assert_eq!(
            // SAFETY: `deferred_proj` provides 16 writable `f32` elements.
            unsafe { acacia_camera3d_get_projection_matrix(entity, deferred_proj.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            deferred_proj,
            camera_from_ffi(updated).unwrap().projection_matrix().to_glam().to_cols_array()
        );
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");
}

// --- Deferred read-through overlay (read-your-writes) ---

use acacia_core::Vector3;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred};
