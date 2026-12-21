use super::*;
use acacia_render::camera::{CameraViewportPixels, CurrentRenderCameraOutput};
use glam::Vec4;

fn default_camera() -> Camera3D {
    Camera3D {
        projection_type: ProjectionType::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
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
    let proj = cam.projection_matrix();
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
    let proj = cam.projection_matrix();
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
        projection_type: ProjectionType::Orthographic {
            left: -10.0,
            right: 10.0,
            bottom: -10.0,
            top: 10.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    };
    let proj = cam.projection_matrix();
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
    let view = cam.view_matrix(&transform);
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

#[test]
fn near_far_accessors() {
    let cam = default_camera();
    assert_eq!(cam.near(), 0.1);
    assert_eq!(cam.far(), 100.0);
}

#[test]
fn frustum_contains_sphere_inside() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere at +5 Z (in front of the camera) should be visible
    assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, 5.0), 1.0));
}

#[test]
fn frustum_rejects_sphere_behind() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere behind the camera at -100 Z should be rejected
    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -100.0), 1.0));
}

#[test]
fn frustum_rejects_sphere_far_left() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere far to the left
    assert!(!frustum.contains_sphere(Vec3::new(-1000.0, 0.0, -5.0), 1.0));
}

#[test]
fn frustum_contains_sphere_on_edge() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere exactly on the near plane (conservative: should include)
    assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, -0.1), 0.5));
}

#[test]
fn frustum_rejects_sphere_beyond_far() {
    let cam = default_camera();
    let transform = identity_transform();
    let frustum = cam.frustum(&transform);
    // Sphere beyond far plane
    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -200.0), 1.0));
}

#[test]
fn projection_matches_glam_reference() {
    let fov_y = std::f32::consts::FRAC_PI_4;
    let aspect = 16.0 / 9.0;
    let near = 0.1;
    let far = 500.0;
    let cam = Camera3D {
        projection_type: ProjectionType::Perspective {
            fov_y,
            aspect,
            near,
            far,
        },
        ..Default::default()
    };
    let expected = perspective(fov_y, aspect, near, far);
    let got = cam.projection_matrix();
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
    assert_eq!(cam.clear_color, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(cam.viewport, CameraViewport::FULL);
    assert_eq!(cam.culling_mask, u32::MAX);
    assert_eq!(cam.target_texture, 0);
    assert_eq!(cam.render_type, CameraRenderType::Base);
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
