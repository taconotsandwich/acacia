use super::*;

#[test]
fn ruler_keeps_familiar_short_ticks_and_bounds_extreme_durations() {
    assert_eq!(
        ruler_ticks(1.0),
        (0..=10).map(|i| i as f32 / 10.0).collect::<Vec<_>>()
    );
    assert_eq!(
        ruler_ticks(30.0),
        vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0]
    );
    for duration in [0.01, 90.0, 3600.0, 86400.0, f32::MAX] {
        let ticks = ruler_ticks(duration);
        assert!(!ticks.is_empty() && ticks.len() <= 11);
        assert_eq!(ticks[0], 0.0);
        assert!(ticks.iter().all(|t| t.is_finite() && *t <= duration));
        assert!(ticks.windows(2).all(|pair| pair[0] < pair[1]));
    }
    for duration in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert_eq!(ruler_ticks(duration), vec![0.0]);
    }
}
