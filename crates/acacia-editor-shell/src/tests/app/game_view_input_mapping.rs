use super::*;

fn assert_point((x, y): (f32, f32), (want_x, want_y): (f32, f32)) {
    assert!((x - want_x).abs() < 1.0e-2, "x was {x}, wanted {want_x}");
    assert!((y - want_y).abs() < 1.0e-2, "y was {y}, wanted {want_y}");
}

#[test]
fn panel_point_maps_boundaries_and_out_of_bounds_without_clamping() {
    // A 1:1 buffer on a 2x display: the panel corners land exactly on the
    // buffer corners, and points past the panel keep running past the buffer
    // because the mapping is affine with no clamp of its own.
    let panel = |x: f32, y: f32| panel_point_to_buffer_px(735.0, 438.0, 2.0, 1470, 876, x, y);
    assert_point(panel(0.0, 0.0), (0.0, 0.0));
    assert_point(panel(735.0, 438.0), (1470.0, 876.0));
    assert_point(panel(-10.0, -5.0), (-20.0, -10.0));
    assert_point(panel(800.0, 500.0), (1600.0, 1000.0));
}

#[test]
fn panel_point_maps_letterbox_bars_outside_the_buffer() {
    // A 1920x1080 buffer contained in an 800x600-logical panel on a 2x display
    // (1600x1200 device) leaves 150-device-pixel bars above and below. The
    // image's own edges map to 0 and to the buffer extent, while a point in a
    // bar maps outside the buffer so gameplay can tell it missed the image.
    let panel = |x: f32, y: f32| panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, x, y);
    assert_point(panel(0.0, 75.0), (0.0, 0.0));
    assert_point(panel(800.0, 525.0), (1920.0, 1080.0));
    assert_point(panel(400.0, 0.0), (960.0, -180.0));
    assert_point(panel(400.0, 600.0), (960.0, 1260.0));
}

#[test]
fn panel_point_mapping_survives_degenerate_panel_and_buffer_sizes() {
    // A zero panel, a zero buffer and a zero scale are all clamped away, so a
    // pointer event that arrives before the panel has a size stays finite.
    let (x, y) = panel_point_to_buffer_px(0.0, 0.0, 0.0, 0, 0, 12.0, 8.0);
    assert!((x - 0.012).abs() < 1.0e-6, "x was {x}");
    assert!((y - 0.008).abs() < 1.0e-6, "y was {y}");

    // A sized panel with an empty buffer contains a single pixel, so the panel
    // center still maps to that pixel's center.
    assert_point(
        panel_point_to_buffer_px(800.0, 600.0, 2.0, 0, 0, 400.0, 300.0),
        (0.5, 0.5),
    );
}
