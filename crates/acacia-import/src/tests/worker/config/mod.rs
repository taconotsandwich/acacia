use super::*;

#[test]
fn configuration_rejects_unbounded_zero_deadlines() {
    let error = WorkerPoolConfig::new(
        NonZeroUsize::MIN,
        Duration::ZERO,
        Duration::from_secs(1),
        Duration::from_secs(1),
        Duration::from_secs(1),
    )
    .unwrap_err();

    assert_eq!(
        error,
        WorkerPoolConfigError::ZeroDuration {
            field: "startup_timeout",
        }
    );
}
