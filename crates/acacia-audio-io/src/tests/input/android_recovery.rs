use super::*;

#[test]
fn failed_opens_back_off_and_exhaust_even_when_slow() {
    let mut recovery = Recovery::default();
    let mut now = Instant::now();
    for _ in 0..3 {
        recovery.failed("device unavailable".into(), now);
        assert!(!recovery.attempt(now + Duration::from_millis(99)).unwrap());
        now += Duration::from_secs(5);
        assert!(recovery.attempt(now).unwrap());
    }
    recovery.failed("last failure".into(), now);
    let error = recovery.attempt(now + Duration::from_secs(10)).unwrap_err();
    assert_eq!(
        error,
        InputRecoveryError::Exhausted {
            last_error: "last failure".into(),
        }
    );
}

#[test]
fn short_reopens_do_not_replenish_the_budget() {
    let mut recovery = Recovery::default();
    let mut now = Instant::now();
    for _ in 0..3 {
        assert!(recovery.attempt(now).unwrap());
        recovery.captured(now);
        now += Duration::from_millis(999);
        recovery.captured(now);
        recovery.failed("invalidated again".into(), now);
        now += Duration::from_secs(1);
    }
    assert!(recovery.attempt(now).is_err());
}

#[test]
fn sustained_capture_replenishes_the_budget() {
    let mut recovery = Recovery::default();
    let now = Instant::now();
    for _ in 0..3 {
        assert!(recovery.attempt(now).unwrap());
    }
    recovery.captured(now);
    recovery.captured(now + Duration::from_secs(1));
    recovery.failed("later invalidation".into(), now + Duration::from_secs(2));
    for _ in 0..3 {
        assert!(recovery.attempt(now + Duration::from_secs(3)).unwrap());
    }
    assert!(recovery.attempt(now + Duration::from_secs(3)).is_err());
}
