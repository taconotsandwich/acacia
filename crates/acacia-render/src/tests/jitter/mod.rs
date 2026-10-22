use super::*;
use glam::camera::rh::proj::directx::perspective;
use glam::{Vec3, Vec4};

const EPSILON: f32 = 1e-6;

fn assert_near(actual: Vec2, expected: Vec2) {
    assert!(
        actual.abs_diff_eq(expected, EPSILON),
        "{actual} is not {expected}"
    );
}

#[test]
fn a_view_shown_at_its_render_size_jitters_through_eight_halton_points() {
    let phases = jitter_phase_count((64, 48), (64, 48));
    assert_eq!(phases, 8);

    let halton = [
        (1.0 / 4.0, 2.0 / 3.0),
        (3.0 / 4.0, 1.0 / 9.0),
        (1.0 / 8.0, 4.0 / 9.0),
        (5.0 / 8.0, 7.0 / 9.0),
        (3.0 / 8.0, 2.0 / 9.0),
        (7.0 / 8.0, 5.0 / 9.0),
        (1.0 / 16.0, 8.0 / 9.0),
        (1.0 / 2.0, 1.0 / 3.0),
    ];
    for (frame, (x, y)) in (1..).zip(halton) {
        let expected = Vec2::new(x, y) - 0.5;
        assert_near(jitter_pixels(frame, phases), expected);
        assert_near(jitter_pixels(frame + u64::from(phases), phases), expected);
    }
}

#[test]
fn an_upscaled_view_jitters_through_more_phases() {
    assert_eq!(jitter_phase_count((32, 32), (64, 64)), 32);
    assert_eq!(jitter_phase_count((48, 27), (64, 36)), 15);
    assert_eq!(
        jitter_phase_count((64, 64), (32, 32)),
        JITTER_PHASES,
        "a view rendered larger than it is shown goes through the base phases"
    );
}

#[test]
fn every_jitter_lies_within_half_a_pixel_of_the_centre() {
    let phases = jitter_phase_count((32, 32), (64, 64));
    for frame in 0..u64::from(phases) {
        let jitter = jitter_pixels(frame, phases);
        assert!(
            jitter.abs().cmple(Vec2::splat(0.5)).all(),
            "frame {frame}: {jitter}"
        );
    }
}

#[test]
fn a_jittered_projection_moves_the_image_by_its_pixels() {
    let size = (64, 32);
    let pixels = Vec2::new(0.25, -0.375);
    let jitter = jitter_clip(pixels, size);
    assert_near(jitter, Vec2::new(0.5 / 64.0, 0.75 / 32.0));

    let projection = perspective(1.0, 2.0, 0.1, 100.0);
    let jittered = jitter_projection(projection, jitter);
    let point = Vec4::new(1.0, -2.0, -7.0, 1.0);
    let ndc = |clip: Vec4| clip.truncate() / clip.w;
    let to_pixels = |ndc: Vec3| {
        Vec2::new(
            (ndc.x + 1.0) * 0.5 * size.0 as f32,
            (1.0 - ndc.y) * 0.5 * size.1 as f32,
        )
    };

    let moved = to_pixels(ndc(jittered * point)) - to_pixels(ndc(projection * point));
    assert!(moved.abs_diff_eq(pixels, 1e-4), "{moved} is not {pixels}");
    assert!(
        (ndc(jittered * point).z - ndc(projection * point).z).abs() < EPSILON,
        "the jitter keeps depth"
    );
}
