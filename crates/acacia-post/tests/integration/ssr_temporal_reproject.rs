//! CPU property test for the SSR temporal reprojection math.
//!
//! The SSR temporal shader (`shaders/post/ssr_temporal.wgsl`) uses the exact
//! same reprojection as the SSAO temporal pass, so it shares the Rust ports
//! [`acacia_post::reproject_to_prev_uv`] and [`acacia_post::unproject_to_world`]
//! rather than duplicating the math. This test exercises those helpers from an
//! SSR perspective: reconstructing a reflective surface point from the current
//! frame's depth and reprojecting it into the previous frame to locate the
//! reflection-history texel.
//!
//! Validates:
//!   * unproject -> reproject round-trips to the original UV under a static
//!     camera (the no-motion case must blend history at the same texel);
//!   * a known camera dolly shifts the reprojected UV by the analytically
//!     expected amount (so motion picks the correct history texel);
//!   * a point that reprojects outside `[0, 1]^2` is classified as reject (the
//!     reflection has no valid history and the shader must keep the current
//!     frame).

use acacia_post::{reproject_to_prev_uv, unproject_to_world};
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec2, Vec3};

/// A canonical right-handed perspective view-projection looking down -Z from
/// the origin. Matches `Camera3D::projection_matrix` / `view_matrix` for an
/// identity transform, and the SSR snapshot fixture's camera.
fn camera_view_proj() -> Mat4 {
    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let view = look_at_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
    proj * view
}

#[test]
fn static_camera_reflection_point_round_trips() {
    let view_proj = camera_view_proj();
    let inv_view_proj = view_proj.inverse();

    // A spread of on-screen UVs at a mid-scene NDC depth. Each unprojects to a
    // reflective surface point that must reproject onto itself under the static
    // camera, so the temporal resolve blends history from the same texel.
    let depth = 0.55f32;
    for &uv in &[
        Vec2::new(0.5, 0.5),
        Vec2::new(0.3, 0.7),
        Vec2::new(0.85, 0.15),
        Vec2::new(0.12, 0.12),
        Vec2::new(0.92, 0.88),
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
fn camera_dolly_shifts_reprojected_uv_as_expected() {
    // Current camera at the origin; previous frame the camera was dollied a
    // small amount along world +X. A reflective point dead-ahead on the current
    // view axis appeared shifted toward -X in the previous frame (it was to the
    // camera's left). The shift is small and the point deep in the frustum so
    // the reprojection stays on-screen.
    let proj = perspective(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let view_now = look_at_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
    let view_proj_now = proj * view_now;
    let inv_now = view_proj_now.inverse();

    let prev_eye = Vec3::new(0.05, 0.0, 0.0);
    let view_prev = look_at_mat4(prev_eye, prev_eye + Vec3::NEG_Z, Vec3::Y);
    let view_proj_prev = proj * view_prev;

    let depth = 0.9f32;
    let world = unproject_to_world(inv_now, Vec2::new(0.5, 0.5), depth);

    // Analytic expectation: project `world` with the previous view-projection
    // directly. The helper must reproduce this exactly.
    let clip = view_proj_prev * world.extend(1.0);
    let ndc = clip.truncate() / clip.w;
    let expected_uv = Vec2::new(ndc.x, ndc.y) * 0.5 + Vec2::splat(0.5);

    let reproj = reproject_to_prev_uv(world, view_proj_prev);
    assert!(!reproj.rejected(), "expected on-screen reprojection");
    assert!(
        (reproj.prev_uv - expected_uv).length() < 1e-5,
        "reprojected UV {:?} != analytic {:?}",
        reproj.prev_uv,
        expected_uv
    );
    assert!(
        reproj.prev_uv.x < 0.5,
        "expected centre point to be left-of-centre last frame, got u={}",
        reproj.prev_uv.x
    );
}

#[test]
fn offscreen_reflection_history_is_rejected() {
    // Take an on-screen reflective point, then move the previous camera far
    // along +X so it reprojects well off the left edge of the previous frame —
    // there is no valid reflection history, so the resolve keeps the current
    // frame.
    let view_proj = camera_view_proj();
    let inv_view_proj = view_proj.inverse();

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
