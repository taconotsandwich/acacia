#[cfg(test)]
use super::super::camera::{perspective_projection, view_projection};
use super::*;

#[test]
fn a_screen_rect_marks_the_requested_edges() {
    let width = 8;
    let height = 8;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }

    let mut marks = OverlayMarks::new(width as u32, height as u32);
    marks.screen_rect([1, 2, 4, 3], [255, 0, 0, 255]);
    marks.paint(&mut frame, None);

    let top_left = (2 * width + 1) * 4;
    let bottom_right = (5 * width + 5) * 4;
    assert_eq!(frame[top_left], 255);
    assert_eq!(frame[bottom_right], 255);
}

#[test]
fn ray_aabb_hits_box_ahead_and_misses_to_the_side() {
    // From -Z aimed along +Z, a unit box at the origin is entered at t ~= 4.
    let hit = ray_aabb(
        Vec3::new(0.0, 0.0, -5.0),
        Vec3::Z,
        Vec3::splat(-1.0),
        Vec3::splat(1.0),
    );
    assert!((hit.expect("ray should hit") - 4.0).abs() < 1e-4);

    // Same origin aimed along +X never enters the box.
    assert!(
        ray_aabb(
            Vec3::new(0.0, 0.0, -5.0),
            Vec3::X,
            Vec3::splat(-1.0),
            Vec3::splat(1.0),
        )
        .is_none()
    );
}

#[test]
fn ray_aabb_world_tracks_the_entity_transform() {
    let (min, max) = ([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
    let origin = Vec3::new(0.0, 0.0, -5.0);
    let dir = Vec3::Z;
    assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::ZERO)).is_some());
    // Translated far aside, the same ray misses it.
    assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::new(100.0, 0.0, 0.0))).is_none());
}

#[test]
fn camera_ray_center_aims_along_the_view_and_hits_a_centered_cube() {
    // Local +Z is the forward direction (matching `Camera3D::view_matrix`
    // and `Transform3D.Forward`), so an identity-rotation camera at (0,0,-5)
    // looks along +Z toward a cube at the origin.
    let eye = at(Vec3::new(0.0, 0.0, -5.0));
    let view_proj = view_projection(&eye, perspective_projection(1.0));
    let (origin, dir) = camera_ray_through_pixel(view_proj, 256.0, 256.0, 128.0, 128.0);
    assert!(
        (origin - Vec3::new(0.0, 0.0, -4.9)).length() < 1e-4,
        "the ray should start on the near plane ahead of the eye, starts at {origin:?}"
    );
    assert!(
        dir.z > 0.99,
        "center ray should point along +Z, got {dir:?}"
    );
    assert!(ray_aabb_world(origin, dir, [-0.5; 3], [0.5; 3], &at(Vec3::ZERO)).is_some());
}

#[test]
fn camera_ray_top_pixel_tilts_upward() {
    let eye = at(Vec3::new(0.0, 0.0, -5.0));
    let view_proj = view_projection(&eye, perspective_projection(1.0));
    let (_, dir) = camera_ray_through_pixel(view_proj, 256.0, 256.0, 128.0, 10.0);
    assert!(
        dir.y > 0.0,
        "top-of-screen ray should tilt upward, got {dir:?}"
    );
}

/// Pixels the authoring guides paint over the black base frame for one
/// light at the origin.
pub fn light_guide_pixels(
    add_light: impl FnOnce(&mut ViewportRenderer, acacia_core::Entity),
) -> usize {
    let mut r = ViewportRenderer::new(64, 64);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    add_light(&mut r, entity);
    r.presentable_frame()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
        .count()
}
