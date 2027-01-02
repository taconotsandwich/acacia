use super::*;
use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use acacia_render::camera::{CameraViewportPixels, CurrentRenderCameraOutput};
use glam::Vec4;

fn default_camera() -> Camera3D {
    Camera3D {
        projection: Projection {
            aspect: 1.0,
            ..Projection::default()
        },
        lens: CameraLens::default()
            .with_field_of_view(std::f32::consts::FRAC_PI_2)
            .with_near_clip(0.1)
            .with_far_clip(100.0),
        ..Default::default()
    }
}

fn identity_transform() -> WorldTransform3D {
    WorldTransform3D::identity()
}

#[test]
fn viewport_aspect_tracks_target_size() {
    let full = CameraViewport::FULL;
    assert!((acacia_render::engine::viewport_aspect(full, 1920, 1080) - 1920.0 / 1080.0).abs() < 1.0e-3);
    assert!((acacia_render::engine::viewport_aspect(full, 800, 600) - 800.0 / 600.0).abs() < 1.0e-3);
    let half = CameraViewport {
        x: 0.5,
        y: 0.0,
        width: 0.5,
        height: 1.0,
    };
    assert!((acacia_render::engine::viewport_aspect(half, 1000, 1000) - 0.5).abs() < 1.0e-2);
}

#[test]
fn perspective_projection_matrix_is_finite() {
    let cam = default_camera();
    let proj = cam.projection_matrix().to_glam();
    for i in 0..4 {
        for j in 0..4 {
            assert!(proj.col(i)[j].is_finite());
        }
    }
}

#[test]
fn perspective_projection_keeps_ndc_y_up() {
    // The wgpu NDC is Y-up with Z in [0, 1], the convention glam groups under
    // `camera::rh::proj::directx`. Its Y-down sibling `::vulkan` differs from it
    // in exactly one element -- the sign of column 1, row 1 -- so pinning that
    // sign is what stops a projection built for the wrong convention from
    // rendering every 3D camera upside down. The reference comparison below
    // cannot catch it: that test builds its expectation from the same glam call
    // the production code makes, so it agrees with itself under either module.
    let cam = default_camera();
    let proj = cam.projection_matrix().to_glam();
    assert!(
        proj.col(1)[1] > 0.0,
        "projection flips Y; expected a Y-up NDC, got proj[1][1] = {}",
        proj.col(1)[1]
    );
    // Z maps to [0, 1] rather than OpenGL's [-1, 1]: the near plane lands at 0.
    let near_point = proj * Vec4::new(0.0, 0.0, -0.1, 1.0);
    assert!(
        (near_point.z / near_point.w).abs() < 1.0e-5,
        "near plane should map to depth 0, got {}",
        near_point.z / near_point.w
    );
}

#[test]
fn orthographic_projection_matrix_is_finite() {
    let cam = Camera3D {
        projection: Projection {
            projection_type: ProjectionType::Orthographic,
            aspect: 1.0,
            orthographic_size: 20.0,
        },
        lens: CameraLens::default().with_near_clip(0.1).with_far_clip(100.0),
        ..Default::default()
    };
    let proj = cam.projection_matrix().to_glam();
    for i in 0..4 {
        for j in 0..4 {
            assert!(proj.col(i)[j].is_finite());
        }
    }
}

#[test]
fn view_matrix_at_origin_looking_pos_z() {
    let cam = default_camera();
    let transform = identity_transform();
    let view = cam.view_matrix(&transform).to_glam();
    // At identity the camera looks along +Z (the node-forward convention).
    let expected = look_at_mat4(Vec3::ZERO, Vec3::Z, Vec3::Y);
    for i in 0..4 {
        for j in 0..4 {
            assert!(
                (view.col(i)[j] - expected.col(i)[j]).abs() < 1e-5,
                "view[{i}][{j}] = {} != {}",
                view.col(i)[j],
                expected.col(i)[j]
            );
        }
    }
}

/// Both projections clip at the lens's planes: depth 0 at its near clip
/// plane and 1 at its far one, and the field of view only frames a
/// perspective camera.
#[test]
fn both_projections_clip_at_the_lens_planes() {
    for projection_type in [ProjectionType::Perspective, ProjectionType::Orthographic] {
        let projection = Projection {
            projection_type,
            aspect: 1.0,
            orthographic_size: 2.0,
        };
        let cam = Camera3D {
            projection,
            lens: CameraLens::default().with_near_clip(0.5).with_far_clip(50.0),
            ..Default::default()
        };
        let proj = cam.projection_matrix().to_glam();
        let depth = |distance: f32| {
            let point = proj * Vec4::new(0.0, 0.0, -distance, 1.0);
            point.z / point.w
        };
        assert!(depth(0.5).abs() < 1.0e-5, "{projection:?} near depth {}", depth(0.5));
        assert!(
            (depth(50.0) - 1.0).abs() < 1.0e-5,
            "{projection:?} far depth {}",
            depth(50.0)
        );

        let mut wide = cam.clone();
        wide.lens.field_of_view = 2.0;
        let framed = wide.projection_matrix().to_glam() != proj;
        assert_eq!(framed, projection_type == ProjectionType::Perspective, "{projection:?}");
    }
}

/// The aspect and the orthographic size outlive a switch of the projection
/// type, and frame the orthographic view volume.
#[test]
fn switching_the_projection_type_keeps_the_aspect_and_the_orthographic_size() {
    let mut camera = Camera3D::default()
        .with_aspect(2.0)
        .unwrap()
        .with_orthographic_size(8.0)
        .unwrap();
    camera.set_projection_type(ProjectionType::Orthographic);
    assert_eq!([camera.aspect(), camera.orthographic_size()], [2.0, 8.0]);
    let corner = camera.projection_matrix().to_glam() * Vec4::new(8.0, 4.0, -1.0, 1.0);
    assert!((corner.x.abs() - 1.0).abs() < 1e-6 && (corner.y.abs() - 1.0).abs() < 1e-6);

    camera.set_projection_type(ProjectionType::Perspective);
    assert_eq!([camera.aspect(), camera.orthographic_size()], [2.0, 8.0]);
}

#[test]
fn the_setters_refuse_what_no_camera_can_draw_with() {
    let mut camera = Camera3D::default();
    let untouched = camera.clone();
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(camera.set_aspect(bad), Err(Camera3DError::AspectOutOfRange));
        assert_eq!(
            camera.set_orthographic_size(bad),
            Err(Camera3DError::OrthographicSizeOutOfRange)
        );
        assert_eq!(camera.set_shutter_time(bad), Err(Camera3DError::ShutterTimeOutOfRange));
        assert_eq!(camera.set_iso(bad), Err(Camera3DError::IsoOutOfRange));
        assert_eq!(camera.set_focal_length(bad), Err(Camera3DError::FocalLengthOutOfRange));
    }
    let outside = CameraViewport {
        x: 0.5,
        ..CameraViewport::FULL
    };
    assert_eq!(camera.set_viewport(outside), Err(Camera3DError::ViewportOutOfRange));
    assert_eq!(
        Camera3D::default().with_viewport(outside).err(),
        Some(Camera3DError::ViewportOutOfRange)
    );
    let lens = CameraLens::default();
    for (lens, error) in [
        (lens.with_field_of_view(0.0), Camera3DError::FieldOfViewOutOfRange),
        (
            lens.with_field_of_view(std::f32::consts::PI),
            Camera3DError::FieldOfViewOutOfRange,
        ),
        (lens.with_near_clip(0.0), Camera3DError::ClipPlanesOutOfRange),
        (
            lens.with_near_clip(5.0).with_far_clip(5.0),
            Camera3DError::ClipPlanesOutOfRange,
        ),
        (lens.with_sensor_height(0.0), Camera3DError::SensorHeightOutOfRange),
        (lens.with_aperture(0.0), Camera3DError::ApertureOutOfRange),
        (lens.with_focus_distance(0.0), Camera3DError::FocusDistanceOutOfRange),
        (lens.with_blade_count(2), Camera3DError::BladeCountOutOfRange),
        (
            lens.with_blade_rotation(f32::NAN),
            Camera3DError::BladeRotationOutOfRange,
        ),
        (lens.with_blade_curvature(-0.1), Camera3DError::BladeCurvatureOutOfRange),
        (lens.with_blade_curvature(1.1), Camera3DError::BladeCurvatureOutOfRange),
    ] {
        assert_eq!(camera.set_lens(lens), Err(error));
    }
    let exposure = crate::ExposureSettings::default();
    for (exposure, error) in [
        (exposure.with_ev100(f32::NAN), Camera3DError::ExposureValueOutOfRange),
        (
            exposure.with_compensation(f32::INFINITY),
            Camera3DError::ExposureValueOutOfRange,
        ),
        (
            exposure.with_dark_to_light_speed(-1.0),
            Camera3DError::ExposureSpeedOutOfRange,
        ),
        (
            exposure.with_light_to_dark_speed(f32::NAN),
            Camera3DError::ExposureSpeedOutOfRange,
        ),
        (
            exposure.with_low_percent(-1.0),
            Camera3DError::ExposurePercentOutOfRange,
        ),
        (
            exposure.with_high_percent(101.0),
            Camera3DError::ExposurePercentOutOfRange,
        ),
    ] {
        assert_eq!(camera.set_exposure(exposure), Err(error));
    }
    assert_eq!(format!("{camera:?}"), format!("{untouched:?}"));
    camera
        .set_lens(lens.with_blade_count(3).with_blade_curvature(1.0))
        .unwrap();
}

/// A tween on the field of view claims the four bytes of the lens's field
/// of view, apart from the projection and the rest of the lens.
#[test]
fn the_lens_field_of_view_offset_addresses_the_lens_field_of_view() {
    let offset = crate::engine::camera_3d_lens_field_of_view_offset();
    assert_eq!(
        offset,
        core::mem::offset_of!(Camera3D, lens) + core::mem::offset_of!(CameraLens, field_of_view)
    );
    let projection = core::mem::offset_of!(Camera3D, projection);
    assert!(offset + size_of::<f32>() <= projection || offset >= projection + size_of::<Projection>());
}

#[test]
fn frustum_contains_sphere_inside() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere at +5 Z (in front of the camera) should be visible
    assert!(frustum.contains_sphere(Vector3::new(0.0, 0.0, 5.0), 1.0));
}

#[test]
fn frustum_rejects_sphere_behind() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere behind the camera at -100 Z should be rejected
    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -100.0), 1.0));
}

#[test]
fn frustum_rejects_sphere_far_left() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere far to the left
    assert!(!frustum.contains_sphere(Vector3::new(-1000.0, 0.0, -5.0), 1.0));
}

#[test]
fn frustum_contains_sphere_on_edge() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere exactly on the near plane (conservative: should include)
    assert!(frustum.contains_sphere(Vector3::new(0.0, 0.0, -0.1), 0.5));
}

#[test]
fn frustum_rejects_sphere_beyond_far() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere beyond far plane
    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -200.0), 1.0));
}

#[test]
fn camera3d_frustum_clips_at_exact_near_and_far_planes_for_both_projections() {
    for projection_type in [ProjectionType::Perspective, ProjectionType::Orthographic] {
        let projection = Projection {
            projection_type,
            aspect: 1.0,
            orthographic_size: 8.0,
        };
        let cam = Camera3D {
            projection,
            lens: CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_2)
                .with_near_clip(2.0)
                .with_far_clip(20.0),
            ..Default::default()
        };
        let frustum = cam.frustum(&identity_transform());
        let near_dist = frustum.near().signed_distance(Vector3::new(0.0, 0.0, 2.0));
        assert!(
            near_dist.abs() < 1.0e-5,
            "{projection:?}: point on near plane had distance {near_dist}"
        );
        let far_dist = frustum.far().signed_distance(Vector3::new(0.0, 0.0, 20.0));
        assert!(
            far_dist.abs() < 1.0e-5,
            "{projection:?}: point on far plane had distance {far_dist}"
        );
        assert!(
            !frustum.contains_sphere(Vector3::new(0.0, 0.0, 1.5), 0.1),
            "{projection:?}: point between camera and near plane must be culled"
        );
        assert!(
            frustum.contains_sphere(Vector3::new(0.0, 0.0, 2.1), 0.05),
            "{projection:?}: point just inside near plane must be kept"
        );
        assert!(
            frustum.contains_sphere(Vector3::new(0.0, 0.0, 19.9), 0.05),
            "{projection:?}: point just inside far plane must be kept"
        );
        assert!(
            !frustum.contains_sphere(Vector3::new(0.0, 0.0, 20.2), 0.1),
            "{projection:?}: point beyond far plane must be culled"
        );
    }
}

#[test]
fn projection_matches_glam_reference() {
    let fov_y = std::f32::consts::FRAC_PI_4;
    let aspect = 16.0 / 9.0;
    let near = 0.1;
    let far = 500.0;
    let cam = Camera3D {
        projection: Projection {
            aspect,
            ..Projection::default()
        },
        lens: CameraLens::default()
            .with_field_of_view(fov_y)
            .with_near_clip(near)
            .with_far_clip(far),
        ..Default::default()
    };
    let expected = perspective(fov_y, aspect, near, far);
    let got = cam.projection_matrix().to_glam();
    for i in 0..4 {
        for j in 0..4 {
            assert!(
                (got.col(i)[j] - expected.col(i)[j]).abs() < 1e-6,
                "proj[{i}][{j}] mismatch"
            );
        }
    }
}

#[test]
fn default_camera_output_metadata_is_full_target() {
    let cam = Camera3D::default();
    assert_eq!(cam.clear_mode, CameraClearMode::Sky);
    assert_eq!(cam.clear_color, acacia_core::Color::BLACK);
    assert_eq!(cam.viewport, CameraViewport::FULL);
    assert_eq!(cam.culling_mask, u32::MAX);
    assert_eq!(cam.target_texture, acacia_core::TextureRef::nil());
    assert_eq!(cam.render_type, CameraRenderType::Base);
}

#[test]
fn target_texture_accepts_render_targets_and_refuses_asset_and_runtime_kinds() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_core::{AssetId, TextureKind, TextureRef};
    use acacia_render::TargetTextureError;

    let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(7));
    let render_asset = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));
    let image_asset = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(9));

    let mut cam = Camera3D::default().with_target_texture(render).unwrap();
    assert_eq!(cam.target_texture(), render);
    cam.set_target_texture(render_asset).unwrap();
    assert_eq!(cam.target_texture(), render_asset);
    cam.set_target_texture(TextureRef::nil()).unwrap();
    assert_eq!(cam.target_texture(), TextureRef::nil());

    assert_eq!(
        cam.set_target_texture(image_asset),
        Err(TargetTextureError::UnsupportedKind(TextureKind::Texture))
    );
    assert_eq!(
        cam.set_target_texture(runtime),
        Err(TargetTextureError::UnsupportedKind(TextureKind::RuntimeTexture))
    );
    assert_eq!(cam.target_texture(), TextureRef::nil());
}

#[test]
fn viewport_converts_to_pixel_rect() {
    let viewport = CameraViewport {
        x: 0.25,
        y: 0.5,
        width: 0.5,
        height: 0.25,
    };
    assert_eq!(
        acacia_render::engine::viewport_pixel_rect(viewport, 1920, 1080),
        CameraViewportPixels {
            x: 480,
            y: 540,
            width: 960,
            height: 270,
        }
    );
}

#[test]
fn viewport_sanitizes_invalid_values_to_full_target() {
    let viewport = CameraViewport {
        x: f32::NAN,
        y: 0.0,
        width: 0.5,
        height: 0.5,
    };
    assert_eq!(viewport.sanitized(), CameraViewport::FULL);
}

#[test]
fn current_camera_output_state_tracks_skybox_clear() {
    let output = CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: acacia_render::camera::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors: false,
        jitters: false,
    };
    assert_eq!(output.clear_mode, CameraClearMode::Sky);
    assert!(output.clears_color);
    assert!(output.clears_depth);
    assert!(output.draws_sky);
}

#[test]
fn removing_an_overlay_keeps_the_others_and_drops_an_emptied_base() {
    let base = Entity::new(1, 0);
    let first = Entity::new(2, 0);
    let second = Entity::new(3, 0);
    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(base, first);
    stack.add_overlay(base, second);

    stack.remove_overlay(base, first);
    assert_eq!(stack.overlays(base), &[second]);

    stack.remove_overlay(base, second);
    assert!(stack.overlays(base).is_empty());
    assert_eq!(stack.overlay_entities().count(), 0);
}
