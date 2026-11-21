use super::*;
use acacia_benchmark_support::MeasurementTimer;

#[test]
fn failed_retirement_remains_visible_after_the_pool_becomes_idle() {
    let pool = Arc::new(PoolShared::new(1));
    let retirement = pool.retirement();
    retirement.defer();
    retirement.complete(Err("driver retained a pipe after root exit".into()));
    for _ in 0..2 {
        let error = pool.wait_for_retirements(Instant::now()).unwrap_err();
        assert!(error.contains("driver retained a pipe"));
    }
    let mut failure =
        acacia_process_supervisor::check_cancellation("canceled between imports", None, &|| true)
            .unwrap_err();
    append_cleanup(&mut failure, pool.wait_for_retirements(Instant::now()));
    assert!(!failure.cleanup_complete);
    assert_eq!(
        failure.kind,
        acacia_process_supervisor::ProcessRunErrorKind::Canceled
    );
    assert!(String::from_utf8_lossy(&failure.stderr).contains("driver retained a pipe"));
}

#[test]
fn retirement_wait_is_bounded_when_an_active_request_never_returns() {
    let pool = Arc::new(PoolShared::new(1));
    let retirement = pool.retirement();
    let started = Instant::now();
    assert!(
        pool.wait_for_retirements(started + Duration::from_millis(40))
            .is_err()
    );
    MeasurementTimer::since(started).finish("latency.import.retirement-deadline");
    retirement.complete(Ok(()));
    pool.wait_for_retirements(Instant::now()).unwrap();
}
