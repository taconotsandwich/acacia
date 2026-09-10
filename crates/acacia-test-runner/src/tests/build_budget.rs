use super::*;
use crate::{TestBuildRequest, TestImage, TestRunner};
use std::{
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[test]
fn build_budget_defaults_and_invalid_values_are_independent_of_case_timeouts() {
    let request = TestBuildRequest::default();
    assert_eq!(request.timeout, Duration::from_secs(1800));
    let now = Instant::now();
    assert!(request.deadline().unwrap() >= now + request.timeout);
    let case = descriptor();
    for timeout in [Duration::ZERO, Duration::MAX] {
        let request = TestBuildRequest {
            timeout,
            ..Default::default()
        };
        assert_eq!(request.deadline().unwrap_err().kind, FailureKind::Setup);
        let runner = TestRunner::with_builder(|_, _, _| panic!("invalid budget reached builder"));
        assert_eq!(
            runner.with_build_timeout(timeout).err().unwrap().kind,
            FailureKind::Setup
        );
    }
    assert_eq!(case.options.timeout_ms, TestOptions::default().timeout_ms);
}

#[test]
fn configured_budget_reaches_standalone_discovery() {
    let project = tempfile::tempdir().unwrap();
    let timeout = Duration::from_secs(2400);
    let runner = TestRunner::with_builder(move |_, request, _| {
        assert_eq!(request.timeout, timeout);
        assert_eq!(request.host, acacia_test::TestHost::App);
        Err(TestFailure::new(
            FailureKind::Canceled,
            "observed discovery budget",
        ))
    })
    .with_build_timeout(timeout)
    .unwrap();
    assert_eq!(
        runner
            .discover(project.path(), Default::default())
            .unwrap_err()
            .kind,
        FailureKind::Canceled
    );
}

#[test]
fn run_discovery_and_player_build_receive_the_same_configured_budget() {
    let project = tempfile::tempdir().unwrap();
    let mut case = descriptor();
    case.options.host = acacia_test::TestHost::Player;
    case.options.timeout_ms = 234;
    let discover = acacia_test::WorkerResponseEnvelope {
        id: Some(1),
        response: acacia_test::WorkerResponse::Session(Ok(
            acacia_test::TestSessionResponse::Discovered { tests: vec![case] },
        )),
    };
    let shutdown = acacia_test::WorkerResponseEnvelope {
        id: Some(2),
        response: acacia_test::WorkerResponse::Stopped(Ok(())),
    };
    let executable = project.path().join("discovery-worker");
    std::fs::write(
        &executable,
        format!(
        "#!/bin/sh\nread -r request\nprintf '%s\\n' '{}'\nread -r request\nprintf '%s\\n' '{}'\n",
        serde_json::to_string(&discover).unwrap(),
        serde_json::to_string(&shutdown).unwrap(),
    ),
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    let timeout = Duration::from_secs(2700);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let observed = Arc::clone(&requests);
    let runner = TestRunner::with_builder(move |_, request, _| {
        observed.lock().unwrap().push(request);
        if request.host == acacia_test::TestHost::Player {
            return Err(TestFailure::new(
                FailureKind::Canceled,
                "observed Player budget",
            ));
        }
        Ok(TestImage::native(executable.clone()))
    })
    .with_build_timeout(timeout)
    .unwrap();
    let mut discovered_case_timeout = None;
    let failure = runner
        .run(&TestRunRequest::new(project.path()), |event| {
            if let acacia_test::TestEvent::Discovered { descriptor } = event {
                discovered_case_timeout = Some(descriptor.options.timeout_ms);
            }
        })
        .unwrap_err();
    assert_eq!(failure.kind, FailureKind::Canceled);
    assert_eq!(discovered_case_timeout, Some(234));
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].host, acacia_test::TestHost::App);
    assert_eq!(requests[1].host, acacia_test::TestHost::Player);
    assert!(requests.iter().all(|request| request.timeout == timeout));
}
