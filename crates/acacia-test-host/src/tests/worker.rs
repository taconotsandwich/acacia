use std::io::Cursor;

use acacia_test::{FailureKind, TestFailure, TestSessionRequest, TestSessionResponse};

use super::*;

#[derive(Default)]
struct Worker {
    calls: usize,
    shutdowns: usize,
    fail_shutdown: bool,
}
impl ProjectTestWorker for Worker {
    fn test_session(&mut self, _: TestSessionRequest) -> Result<TestSessionResponse, TestFailure> {
        self.calls += 1;
        Err(TestFailure::new(
            FailureKind::Setup,
            "authored fixture missing",
        ))
    }
    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure> {
        self.shutdowns += 1;
        if self.fail_shutdown {
            return Err(TestFailure::new(
                FailureKind::Teardown,
                "fixture cleanup failed",
            ));
        }
        Ok(())
    }
}

#[test]
fn malformed_requests_do_not_dispatch_and_shutdown_runs_once() {
    let mut input = b"not-json\n".to_vec();
    for (id, request) in [
        (7, WorkerRequest::Session(TestSessionRequest::Advance)),
        (8, WorkerRequest::Shutdown),
    ] {
        serde_json::to_writer(&mut input, &WorkerRequestEnvelope { id, request }).unwrap();
        input.push(b'\n');
    }
    let mut worker = Worker::default();
    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output, &mut worker).unwrap();
    assert_eq!(worker.calls, 1);
    assert_eq!(worker.shutdowns, 1);
    let responses: Vec<WorkerResponseEnvelope> = output
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect();
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0].id, None);
    assert!(matches!(responses[0].response, WorkerResponse::Invalid(_)));
    assert_eq!(responses[1].id, Some(7));
    match &responses[1].response {
        WorkerResponse::Session(Err(failure)) => assert_eq!(failure.kind, FailureKind::Setup),
        other => panic!("unexpected response: {other:?}"),
    }
    assert_eq!(responses[2].id, Some(8));
    assert!(matches!(
        responses[2].response,
        WorkerResponse::Stopped(Ok(()))
    ));
}

#[test]
fn disconnected_or_oversized_requests_still_release_the_host() {
    for input in [Vec::new(), vec![b'x'; MAX_REQUEST_BYTES as usize + 1]] {
        let oversized = !input.is_empty();
        let mut worker = Worker::default();
        let outcome = serve(Cursor::new(input), Vec::new(), &mut worker);
        assert_eq!(outcome.is_err(), oversized);
        assert_eq!(worker.calls, 0);
        assert_eq!(worker.shutdowns, 1);
    }
}

struct BrokenOutput;

impl Write for BrokenOutput {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "controller disconnected",
        ))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn broken_output_preserves_the_transport_and_cleanup_failures() {
    let input = serde_json::to_vec(&WorkerRequestEnvelope {
        id: 1,
        request: WorkerRequest::Session(TestSessionRequest::Advance),
    })
    .unwrap();
    let mut worker = Worker {
        fail_shutdown: true,
        ..Worker::default()
    };
    let failure = serve(Cursor::new(input), BrokenOutput, &mut worker).unwrap_err();
    assert!(failure.to_string().contains("controller disconnected"));
    assert!(failure.to_string().contains("fixture cleanup failed"));
    assert_eq!(worker.calls, 1);
    assert_eq!(worker.shutdowns, 1);
}

#[test]
fn explicit_shutdown_failure_is_reported_once() {
    let input = serde_json::to_vec(&WorkerRequestEnvelope {
        id: 9,
        request: WorkerRequest::Shutdown,
    })
    .unwrap();
    let mut worker = Worker {
        fail_shutdown: true,
        ..Worker::default()
    };
    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output, &mut worker).unwrap();
    let response: WorkerResponseEnvelope = serde_json::from_slice(&output).unwrap();
    assert_eq!(response.id, Some(9));
    assert!(matches!(
        response.response,
        WorkerResponse::Stopped(Err(TestFailure {
            kind: FailureKind::Teardown,
            ..
        }))
    ));
    assert_eq!(worker.shutdowns, 1);
}

#[test]
fn local_workers_reject_remote_evidence_without_advancing_the_case() {
    let input = serde_json::to_vec(&WorkerRequestEnvelope {
        id: 5,
        request: WorkerRequest::Evidence(acacia_test::EvidenceRequest::List),
    })
    .unwrap();
    let mut worker = Worker::default();
    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output, &mut worker).unwrap();
    let response: WorkerResponseEnvelope = serde_json::from_slice(&output).unwrap();
    assert_eq!(response.id, Some(5));
    assert!(matches!(
        response.response,
        WorkerResponse::Evidence(Err(TestFailure {
            kind: FailureKind::Capability,
            ..
        }))
    ));
    assert_eq!(worker.calls, 0);
    assert_eq!(worker.shutdowns, 1);
}
