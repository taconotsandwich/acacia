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
