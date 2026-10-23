use super::*;

#[test]
fn a_delayed_old_histogram_cannot_finish_a_changed_views_convergence() {
    let meter = LuminanceMeter::default();
    let histogram = LuminanceHistogram {
        bins: [1; 256],
        pre_exposure: 1.0,
    };
    let at = |value| SubmissionId::new(value).unwrap();
    // The CPU sees submission 1 while two older-view measurements are
    // still in flight. A changed view needs a later measurement.
    {
        let mut ring = meter.ring();
        ring.latest = Some((at(1), histogram.clone()));
        ring.last_submitted = Some(at(3));
    }
    assert!(meter.latest_current().is_some());
    meter.expect_new_measurement();
    for submission in 1..=3 {
        meter.ring().latest = Some((at(submission), histogram.clone()));
        assert!(
            meter.latest_current().is_none(),
            "old measurement {submission}"
        );
        assert!(
            meter.latest().is_some(),
            "adaptation still has a measurement"
        );
    }
    meter.ring().latest = Some((at(4), histogram));
    assert!(
        meter.latest_current().is_some(),
        "the new view has reached the CPU"
    );
}
