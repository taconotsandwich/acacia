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
        Err(TestFailure::new(FailureKind::Setup, "authored fixture missing"))
    }
    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure> {
        self.shutdowns += 1;
        if self.fail_shutdown {
            return Err(TestFailure::new(FailureKind::Teardown, "fixture cleanup failed"));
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
    assert!(matches!(responses[2].response, WorkerResponse::Stopped(Ok(()))));
}

/// Set in the process that serves; the test without it is that process's client.
#[cfg(unix)]
const SERVES_ENV: &str = "ACACIA_TEST_HOST_SERVES_STDIO";

#[cfg(unix)]
#[test]
fn what_a_test_prints_is_not_an_answer() {
    use std::{
        os::{fd::AsFd, unix::fs::FileTypeExt},
        process::{Command, Stdio},
    };

    struct Printing;
    impl ProjectTestWorker for Printing {
        fn test_session(&mut self, _: TestSessionRequest) -> Result<TestSessionResponse, TestFailure> {
            println!("a printed line");
            let stdin = std::fs::File::from(io::stdin().as_fd().try_clone_to_owned().unwrap());
            let asked_there = stdin.metadata().unwrap().file_type().is_fifo();
            Err(TestFailure::new(
                FailureKind::Setup,
                format!("reads the requests: {asked_there}"),
            ))
        }
        fn shutdown_test_worker(&mut self) -> Result<(), TestFailure> {
            Ok(())
        }
    }
    if std::env::var_os(SERVES_ENV).is_some() {
        // The answers start on a line of their own, after the test harness's.
        println!();
        serve_stdio(&mut Printing).unwrap();
        std::process::exit(0);
    }
    let mut serving = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "worker::tests::what_a_test_prints_is_not_an_answer",
            "--nocapture",
        ])
        .env(SERVES_ENV, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut requests = serving.stdin.take().unwrap();
    for (id, request) in [
        (1, WorkerRequest::Session(TestSessionRequest::Advance)),
        (2, WorkerRequest::Shutdown),
    ] {
        serde_json::to_writer(&mut requests, &WorkerRequestEnvelope { id, request }).unwrap();
        requests.write_all(b"\n").unwrap();
    }
    drop(requests);
    let output = serving.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let answers: Vec<WorkerResponseEnvelope> = stdout
        .lines()
        .skip_while(|line| !line.starts_with('{'))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        answers.iter().map(|answer| answer.id).collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );
    match &answers[0].response {
        WorkerResponse::Session(Err(failure)) => assert_eq!(failure.message, "reads the requests: false"),
        other => panic!("unexpected response: {other:?}"),
    }
    assert!(String::from_utf8(output.stderr).unwrap().contains("a printed line\n"));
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

#[test]
fn exact_max_request_bytes_is_accepted_and_dispatched() {
    let mut input = serde_json::to_vec(&WorkerRequestEnvelope {
        id: 11,
        request: WorkerRequest::Shutdown,
    })
    .unwrap();
    let padding = MAX_REQUEST_BYTES as usize - input.len() - 1;
    input.resize(input.len() + padding, b' ');
    input.push(b'\n');
    assert_eq!(input.len(), MAX_REQUEST_BYTES as usize);

    let mut worker = Worker::default();
    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output, &mut worker).unwrap();
    let response: WorkerResponseEnvelope = serde_json::from_slice(&output).unwrap();
    assert_eq!(response.id, Some(11));
    assert!(matches!(response.response, WorkerResponse::Stopped(Ok(()))));
    assert_eq!(worker.shutdowns, 1);
}

struct BrokenOutput;

impl Write for BrokenOutput {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "controller disconnected"))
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

#[test]
fn serve_stdio_handles_piped_requests_in_subprocess() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    if std::env::var_os("ACACIA_TEST_WORKER_STDIO").is_some() {
        let mut worker = Worker::default();
        serve_stdio(&mut worker).unwrap();
        assert_eq!(worker.shutdowns, 1);
        std::process::exit(0);
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .env("ACACIA_TEST_WORKER_STDIO", "1")
        .args([
            "--exact",
            "worker::tests::serve_stdio_handles_piped_requests_in_subprocess",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let envelope = WorkerRequestEnvelope {
        id: 42,
        request: WorkerRequest::Shutdown,
    };
    serde_json::to_writer(&mut stdin, &envelope).unwrap();
    stdin.write_all(b"\n").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let reply = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<WorkerResponseEnvelope>(line).ok())
        .find(|env| env.id == Some(42))
        .expect("missing Shutdown response on stdout");
    assert!(matches!(reply.response, WorkerResponse::Stopped(Ok(()))));
}
