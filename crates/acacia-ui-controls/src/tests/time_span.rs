use super::*;

#[test]
fn moving_and_trimming_preserve_the_unmoved_edge_and_bounds() {
    let origin = TimeSpan {
        start: 2.0,
        duration: 3.0,
    };
    assert_eq!(
        drag_time_span(origin, -20.0, 0.05, TimeSpanDrag::Move),
        Some(TimeSpan {
            start: 0.0,
            duration: 3.0
        })
    );
    assert_eq!(
        drag_time_span(origin, 1.0, 0.05, TimeSpanDrag::TrimStart),
        Some(TimeSpan {
            start: 3.0,
            duration: 2.0
        })
    );
    assert_eq!(
        drag_time_span(origin, -20.0, 0.05, TimeSpanDrag::TrimStart),
        Some(TimeSpan {
            start: 0.0,
            duration: 5.0
        })
    );
    let shortest = drag_time_span(origin, 20.0, 0.05, TimeSpanDrag::TrimStart).unwrap();
    assert!((shortest.duration - 0.05).abs() < 1e-12);
    assert_eq!(shortest.start + shortest.duration, 5.0);
    assert_eq!(
        drag_time_span(origin, -20.0, 0.05, TimeSpanDrag::TrimEnd),
        Some(TimeSpan {
            start: 2.0,
            duration: 0.05
        })
    );
}

#[test]
fn short_ranges_and_invalid_geometry_do_not_create_invalid_times() {
    let short = TimeSpan {
        start: 0.0,
        duration: 0.01,
    };
    assert_eq!(
        drag_time_span(short, 1.0, 0.05, TimeSpanDrag::TrimStart),
        Some(short)
    );
    for delta in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(drag_time_span(short, delta, 0.05, TimeSpanDrag::Move).is_none());
    }
    assert!(
        drag_time_span(
            TimeSpan {
                start: f64::MAX,
                duration: f64::MAX
            },
            1.0,
            0.05,
            TimeSpanDrag::Move
        )
        .is_none()
    );
}
