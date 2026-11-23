use crate::event_loop::monitor::pixels_per_inch;

#[test]
fn a_monitor_is_as_dense_as_its_pixels_over_its_width() {
    // A 27-inch 5K panel: 5120 pixels across 596.7 mm.
    let density = pixels_per_inch(5120, 596.7).unwrap();
    assert!((density - 217.94).abs() < 0.01, "{density}");
    // One inch exactly.
    assert_eq!(pixels_per_inch(96, 25.4), Some(96.0));
}

#[test]
fn a_monitor_that_reports_no_size_has_no_density() {
    assert_eq!(pixels_per_inch(1920, 0.0), None);
    assert_eq!(pixels_per_inch(1920, -1.0), None);
    assert_eq!(pixels_per_inch(1920, f64::NAN), None);
    assert_eq!(pixels_per_inch(0, 300.0), None);
}
