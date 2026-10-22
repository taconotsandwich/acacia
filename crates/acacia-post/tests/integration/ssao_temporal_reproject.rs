//! CPU property test for the SSAO temporal reprojection math.
//!
//! Mirrors the reprojection in `shaders/post/ssao_temporal.wgsl` via the Rust
//! ports [`acacia_post::reproject_to_prev_uv`] and
//! [`acacia_post::unproject_to_world`]. The shader and these helpers share the
//! NDC<->UV mapping of `shaders/common/screen_uv.wgsl` (UV y down, NDC y up),
//! so the forward and backward transforms compose to the identity on a static
//! camera.
//!
//! Validates:
//!   * unproject -> reproject round-trips to the original UV under a static
//!     camera (`prev_view_proj == view_proj`);
//!   * a known camera translation shifts the reprojected UV by the analytically
//!     expected amount, the right way up;
//!   * a point that projects outside `[0, 1]^2` is classified as reject.

use acacia_post::{reproject_to_prev_uv, unproject_to_world};
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec2, Vec3};

/// A canonical right-handed perspective view-projection looking down -Z from
/// the origin. Matches `Camera3D::projection_matrix` / `view_matrix` for an
/// identity transform.
fn camera_view_proj() -> Mat4 {
    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let view = look_at_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
    proj * view
}

#[test]
fn static_camera_unproject_reproject_round_trips() {
    let view_proj = camera_view_proj();
    let inv_view_proj = view_proj.inverse();

    // A spread of on-screen UVs at a mid-scene NDC depth. Each unprojects to a
    // world point that must reproject onto itself under the static camera.
    let depth = 0.6f32;
    for &uv in &[
        Vec2::new(0.5, 0.5),
        Vec2::new(0.25, 0.75),
        Vec2::new(0.8, 0.2),
        Vec2::new(0.1, 0.1),
        Vec2::new(0.9, 0.9),
    ] {
        let world = unproject_to_world(inv_view_proj, uv, depth);
        let reproj = reproject_to_prev_uv(world, view_proj);
        assert!(
            !reproj.rejected(),
            "static-camera reprojection of on-screen UV {uv:?} was rejected"
        );
        assert!(
            (reproj.prev_uv - uv).length() < 1e-4,
            "round-trip UV mismatch: started {uv:?}, got {:?}",
            reproj.prev_uv
        );
    }
}

#[test]
fn known_translation_shifts_reprojected_uv_as_expected() {
    // Current camera at the origin; previous camera translated a small amount
    // along world +X (so last frame the camera was slightly to the right). A
    // world point straight ahead on the view axis should, in the previous
    // frame, appear shifted toward -X in screen space (the point was to the
    // camera's left). The point is placed deep in the frustum and the shift is
    // small so the reprojection stays on-screen.
    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let view_now = look_at_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
    let view_proj_now = proj * view_now;
    let inv_now = view_proj_now.inverse();

    // Previous camera position: +0.05 X, same orientation.
    let prev_eye = Vec3::new(0.05, 0.0, 0.0);
    let view_prev = look_at_mat4(prev_eye, prev_eye + Vec3::NEG_Z, Vec3::Y);
    let view_proj_prev = proj * view_prev;

    // World point dead-centre of the current view, deep in the frustum.
    let depth = 0.9f32;
    let world = unproject_to_world(inv_now, Vec2::new(0.5, 0.5), depth);

    // Analytic expectation: project `world` with the previous view-projection
    // directly. The helper must reproduce this exactly.
    let clip = view_proj_prev * world.extend(1.0);
    let ndc = clip.truncate() / clip.w;
    let expected_uv = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);

    let reproj = reproject_to_prev_uv(world, view_proj_prev);
    assert!(!reproj.rejected(), "expected on-screen reprojection");
    assert!(
        (reproj.prev_uv - expected_uv).length() < 1e-5,
        "reprojected UV {:?} != analytic {:?}",
        reproj.prev_uv,
        expected_uv
    );
    // Sanity on direction: with the camera previously to the right (+X), the
    // centred point sat left of centre in that frame, i.e. prev_uv.x < 0.5.
    assert!(
        reproj.prev_uv.x < 0.5,
        "expected centre point to be left-of-centre last frame, got u={}",
        reproj.prev_uv.x
    );
}

#[test]
fn a_camera_lower_last_frame_saw_the_centre_above_it() {
    // UV y runs down the screen, so a point the previous camera, a little
    // lower, saw above its view axis sat above the centre: prev_uv.y < 0.5.
    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let inv_now = camera_view_proj().inverse();
    let world = unproject_to_world(inv_now, Vec2::new(0.5, 0.5), 0.9);

    let prev_eye = Vec3::new(0.0, -0.05, 0.0);
    let view_prev = look_at_mat4(prev_eye, prev_eye + Vec3::NEG_Z, Vec3::Y);
    let reproj = reproject_to_prev_uv(world, proj * view_prev);
    assert!(!reproj.rejected(), "expected on-screen reprojection");
    assert!(
        reproj.prev_uv.y < 0.5,
        "expected the centre point above centre last frame, got v={}",
        reproj.prev_uv.y
    );
}

#[test]
fn offscreen_reprojection_is_rejected() {
    let view_proj = camera_view_proj();
    let inv_view_proj = view_proj.inverse();

    // Take an on-screen point, then move the previous camera far along +X so
    // the point reprojects well off the left edge of the previous frame.
    let depth = 0.5f32;
    let world = unproject_to_world(inv_view_proj, Vec2::new(0.5, 0.5), depth);

    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let far_eye = Vec3::new(50.0, 0.0, 0.0);
    let view_prev = look_at_mat4(far_eye, far_eye + Vec3::NEG_Z, Vec3::Y);
    let view_proj_prev = proj * view_prev;

    let reproj = reproject_to_prev_uv(world, view_proj_prev);
    assert!(
        reproj.rejected(),
        "expected off-screen reprojection to be rejected, prev_uv={:?}",
        reproj.prev_uv
    );
}

#[test]
fn point_behind_previous_camera_is_rejected() {
    // A world point in front of the current camera but behind the previous one
    // (previous camera looked the other way) must be rejected (`clip.w <= 0`).
    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let view_now = look_at_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
    let inv_now = (proj * view_now).inverse();
    let world = unproject_to_world(inv_now, Vec2::new(0.5, 0.5), 0.5);

    // Previous camera looked along +Z (opposite), so the point is behind it.
    let view_prev = look_at_mat4(Vec3::ZERO, Vec3::Z, Vec3::Y);
    let reproj = reproject_to_prev_uv(world, proj * view_prev);
    assert!(
        reproj.rejected(),
        "point behind previous camera must reject"
    );
}
