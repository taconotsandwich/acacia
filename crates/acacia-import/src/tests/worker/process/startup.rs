use super::*;

#[test]
fn readiness_timeout_starts_after_the_process_launch_returns() {
    let (worker, _, _) = WorkerProcess::start_inner(
        &fixture_worker_path(),
        &initialization(),
        Duration::from_secs(5),
        None,
        ProcessRetirement::new(|| {}),
        &crate::ImportPreparationControl::default(),
        |path| {
            let worker = super::super::spawn_contained(path)?;
            std::thread::sleep(Duration::from_secs(6));
            Ok(worker)
        },
    )
    .unwrap_or_else(|error| panic!("a slow launch consumed the readiness budget: {error}"));
    worker.shutdown_until(Instant::now() + Duration::from_secs(5));
}

#[test]
fn a_slow_launch_does_not_extend_the_callers_absolute_deadline() {
    let control = crate::ImportPreparationControl {
        deadline: Some(Instant::now() + Duration::from_secs(1)),
        ..Default::default()
    };
    let retirement = ProcessRetirement::new(|| {});
    let result = WorkerProcess::start_inner(
        &fixture_worker_path(),
        &initialization(),
        Duration::from_secs(5),
        None,
        retirement.clone(),
        &control,
        |path| {
            let worker = super::super::spawn_contained(path)?;
            std::thread::sleep(Duration::from_millis(1100));
            Ok(worker)
        },
    );
    retirement.complete_if_owned();
    match result {
        Err(WorkerStartupError::Process(error)) => {
            assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
            assert!(error.to_string().contains("prepare project importers"), "{error}");
        }
        Err(error) => panic!("caller deadline became a worker readiness error: {error}"),
        Ok((worker, _, _)) => {
            worker.shutdown_until(Instant::now() + Duration::from_secs(5));
            panic!("the caller's absolute deadline must still apply");
        }
    }
}
