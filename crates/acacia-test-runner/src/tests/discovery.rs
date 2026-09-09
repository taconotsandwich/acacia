use super::*;
use crate::{TestImage, TestRunner};
use acacia_test::{TestSessionResponse, WorkerResponse, WorkerResponseEnvelope};
use std::os::unix::fs::PermissionsExt;

fn worker(responses: &[WorkerResponseEnvelope], exit: i32) -> (tempfile::TempDir, TestRunner) {
    let mut script = String::from("#!/bin/sh\n");
    for response in responses {
        let json = serde_json::to_string(response)
            .unwrap()
            .replace(char::from(39), &format!("'{}''", char::from(92)));
        script.push_str(&format!("read -r request\nprintf '%s\\n' '{json}'\n"));
    }
    script.push_str(&format!("exit {exit}\n"));
    script_worker(script)
}

pub(super) fn script_worker(script: String) -> (tempfile::TempDir, TestRunner) {
    let project = tempfile::tempdir().unwrap();
    let path = project.path().join("worker");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let runner = TestRunner::with_builder(move |_, _, _| Ok(TestImage::native(path.clone())));
    (project, runner)
}

fn replies(id: u64, tests: Vec<TestDescriptor>) -> [WorkerResponseEnvelope; 2] {
    [
        WorkerResponseEnvelope {
            id: Some(id),
            response: WorkerResponse::Session(Ok(TestSessionResponse::Discovered { tests })),
        },
        WorkerResponseEnvelope {
            id: Some(2),
            response: WorkerResponse::Stopped(Ok(())),
        },
    ]
}

#[test]
fn discovery_closes_its_worker_and_checks_reply_identity_and_exit_status() {
    let (project, runner) = worker(&replies(1, vec![descriptor()]), 0);
    assert_eq!(
        runner.discover(project.path()).unwrap()[0].id,
        descriptor().id
    );
    let (project, runner) = worker(&replies(99, vec![]), 0);
    assert!(runner
        .discover(project.path())
        .unwrap_err()
        .message
        .contains("does not match request"));
    let (project, runner) = worker(&replies(1, vec![]), 7);
    assert!(runner
        .discover(project.path())
        .unwrap_err()
        .message
        .contains("did not exit successfully"));
}

#[test]
fn discovery_rejects_invalid_or_ambiguous_metadata_before_selection() {
    let (project, runner) = worker(&replies(1, vec![descriptor(), descriptor()]), 0);
    assert!(runner
        .discover(project.path())
        .unwrap_err()
        .message
        .contains("duplicate test identity"));
    let mut invalid = descriptor();
    invalid.options.max_frames = 0;
    let (project, runner) = worker(&replies(1, vec![invalid]), 0);
    assert_eq!(
        runner.discover(project.path()).unwrap_err().kind,
        FailureKind::Setup
    );
}

#[test]
fn worker_rejections_keep_their_failure_kind_and_authored_source() {
    let mut failure = TestFailure::new(FailureKind::Setup, "fixture does not exist");
    failure.source = Some(descriptor().source);
    let mut responses = replies(1, vec![]);
    responses[0].response = WorkerResponse::Session(Err(failure.clone()));
    let (project, runner) = worker(&responses, 0);
    assert_eq!(runner.discover(project.path()).unwrap_err(), failure);
}

#[test]
fn rust_web_cases_report_capability_before_requesting_a_packaged_build() {
    let (project, _) = worker(&replies(1, vec![descriptor()]), 0);
    let executable = project.path().join("worker");
    let runner = TestRunner::with_builder(move |_, request, _| {
        assert_eq!(request.host, acacia_test::TestHost::App);
        Ok(TestImage::native(executable.clone()))
    });
    let mut request = TestRunRequest::new(project.path());
    request.target = crate::TestTarget::Web;
    let mut events = Vec::new();
    let report = runner.run(&request, |event| events.push(event)).unwrap();
    assert_eq!(report.status(), TestStatus::Failed);
    assert_eq!(report.results.len(), 1);
    let failure = &report.results[0].failures[0];
    assert_eq!(failure.kind, FailureKind::Capability);
    assert_eq!(failure.source, Some(descriptor().source));
    assert!(matches!(
        events.last(),
        Some(acacia_test::TestEvent::RunFinished {
            status: TestStatus::Failed,
            ..
        })
    ));
}
