use super::*;

#[test]
fn reported_width_wraps_but_unknown_width_does_not_guess() {
    assert_eq!(timestamp_delta(250, 5, Some(8)), Some(11));
    assert_eq!(timestamp_delta(250, 5, None), None);
    assert_eq!(timestamp_delta(10, 9, Some(8)), None);
    assert_eq!(timestamp_delta(u64::MAX - 2, 2, Some(64)), Some(5));
    assert_eq!(timestamp_delta(0, 0, Some(0)), None);
    assert_eq!(timestamp_delta(0, 0, Some(65)), None);
}

#[test]
fn delayed_results_keep_frame_identity_and_exact_query_count() {
    let labels = vec!["lighting".into(), "post".into()];
    let frame =
        GpuFrameTimings::from_timestamps(42, &labels, &[10, 30, 31, 41], None, 2.0).unwrap();
    assert_eq!(frame.frame_number, 42);
    assert_eq!(frame.passes[0].name, "lighting");
    assert_eq!(frame.passes[0].duration_us, 0.04);
    assert_eq!(frame.passes[1].duration_us, 0.02);
    assert!(GpuFrameTimings::from_timestamps(42, &labels, &[10, 30], None, 2.0).is_none());
    assert!(GpuFrameTimings::from_timestamps(42, &labels, &[0; 4], None, 0.0).is_none());
}
