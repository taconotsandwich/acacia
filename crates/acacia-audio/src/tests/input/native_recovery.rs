use super::*;

#[test]
fn retries_wait_for_peer_teardown_but_exhaust_on_permanent_failure() {
    let mut retry = Retry::default();
    let mut now = Instant::now();
    for millis in [250, 500, 1000] {
        let deadline = retry.failed(now).unwrap();
        assert_eq!(deadline.duration_since(now), Duration::from_millis(millis));
        assert_eq!(retry.waiting(now), Some(deadline));
        assert_eq!(retry.waiting(deadline), None);
        now = deadline;
    }
    assert_eq!(retry.failed(now), None);
    retry = Retry::default();
    assert_eq!(retry.failed(now), Some(now + Duration::from_millis(250)));
}
