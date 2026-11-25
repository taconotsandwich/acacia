use super::*;

#[test]
fn recoverable_outages_keep_retrying_with_a_bounded_rate() {
    let mut retry = Retry::default();
    let mut now = Instant::now();
    for millis in [250, 500, 1000, 2000, 4000, 5000]
        .into_iter()
        .chain(std::iter::repeat_n(5000, 260))
    {
        let deadline = retry.failed(now);
        assert_eq!(deadline.duration_since(now), Duration::from_millis(millis));
        assert_eq!(retry.waiting(now), Some(deadline));
        assert_eq!(retry.waiting(deadline), None);
        now = deadline;
    }
    retry = Retry::default();
    assert_eq!(retry.failed(now), now + Duration::from_millis(250));
}

#[test]
fn capture_open_retries_only_when_a_route_changed_during_setup() {
    let session = crate::session::Session::default();
    let mut attempts = 0;
    let value = open_route_stable(&session, || {
        attempts += 1;
        if attempts == 1 {
            session.route_changed(false);
            Err(acacia_audio_core::AudioError::Device(
                "route invalidated during activation".into(),
            ))
        } else {
            Ok(41)
        }
    })
    .unwrap();
    assert_eq!((attempts, value), (2, 41));
    let mut attempts = 0;
    let result: Result<(), _> = open_route_stable(&session, || {
        attempts += 1;
        Err(acacia_audio_core::AudioError::Device(
            "permanent device failure".into(),
        ))
    });
    assert!(
        matches!(result, Err(acacia_audio_core::AudioError::Device(message)) if message == "permanent device failure")
    );
    assert_eq!(attempts, 1);
}

#[test]
fn capture_open_bounds_route_churn_and_preserves_suspend_consent() {
    for interrupted in [false, true] {
        let session = crate::session::Session::default();
        let mut attempts = 0;
        let result: Result<(), _> = open_route_stable(&session, || {
            attempts += 1;
            session.route_changed(false);
            if interrupted {
                session.interrupted(crate::AudioSessionReason::Interruption);
            }
            Err(acacia_audio_core::AudioError::Device(
                "route still changing".into(),
            ))
        });
        assert!(result.is_err());
        assert_eq!(attempts, if interrupted { 1 } else { 3 });
        assert_eq!(session.suspended(), interrupted);
    }
}

#[test]
fn capture_open_does_not_retry_preparation_failure_after_route_change() {
    let session = crate::session::Session::default();
    let mut attempts = 0;
    let result: Result<(), _> = open_route_stable(&session, || {
        attempts += 1;
        session.route_changed(false);
        Err(acacia_audio_core::AudioError::InvalidParameter {
            name: "capture",
            reason: "invalid preparation",
        })
    });
    assert!(matches!(
        result,
        Err(acacia_audio_core::AudioError::InvalidParameter { .. })
    ));
    assert_eq!(attempts, 1);
}
