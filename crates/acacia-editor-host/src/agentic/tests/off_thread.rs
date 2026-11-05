use super::*;
use crate::session_thread::SessionThread;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    sync::mpsc,
    time::{Duration, Instant},
};

fn exchange(stream: &mut UnixStream, api: &str, arguments: Value) -> Value {
    let request = acacia_editor_protocol::agentic::request(api, arguments).unwrap();
    writeln!(
        stream,
        "{}",
        acacia_editor_protocol::encode_request(&request).unwrap()
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    let response = acacia_editor_protocol::decode_response(&line).unwrap();
    assert!(response.is_success(), "{response:?}");
    serde_json::to_value(response.value).unwrap()
}

#[test]
fn a_stuck_session_still_observes_and_cancels_over_its_socket() {
    let owner = SessionThread::spawn_services(|| {
        Rc::try_unwrap(fixture()).map_err(|_| "Fixture retained the services".into())
    })
    .unwrap();
    let handle = owner.handle();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("stuck.sock");
    let control = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let before = handle.read().snapshot.nodes.len();
    let submitted = exchange(
        &mut stream,
        "agentic.run",
        json!({"batch":[
            {"operation":"fixture.agentic.pending"},
            {"operation":"fixture.agentic.create","args":{"name":"Never"}}
        ]}),
    );
    let id = submitted["jobId"].clone();

    let (entered_tx, entered) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let stuck = handle.clone();
    let stuck = std::thread::spawn(move || {
        stuck.with_services(move |_| {
            entered_tx.send(()).unwrap();
            let _ = released.recv();
        })
    });
    entered.recv_timeout(Duration::from_secs(30)).unwrap();

    // A request reaching the session thread would wait out its 10 second
    // deadline here, and fail.
    let asked = Instant::now();
    let observed = exchange(&mut stream, "agentic.observe", json!({"jobId":id}));
    assert_eq!(observed["job"]["cancellationRequested"], false);
    let session = exchange(&mut stream, "agentic.session", json!({}));
    assert_eq!(session["mode"], "headless");
    let cancelled = exchange(
        &mut stream,
        "agentic.run",
        json!({"operation":"jobs.cancel","args":{"jobId":id}}),
    );
    assert_eq!(cancelled["jobId"], id);
    assert_eq!(cancelled["cancellationRequested"], true);
    assert!(asked.elapsed() < Duration::from_secs(5));

    release.send(()).unwrap();
    stuck.join().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let job = loop {
        let job = exchange(&mut stream, "agentic.observe", json!({"jobId":id}))["job"].clone();
        if !matches!(job["status"].as_str(), Some("queued" | "running")) {
            break job;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(handle.read().snapshot.nodes.len(), before);
    drop(stream);
    drop(control);
    owner.stop().unwrap();
}

#[test]
fn cancelling_a_finished_job_only_reports_it() {
    let services = fixture();
    let submitted = invoke(
        &services,
        "agentic.run",
        json!({"operation":"fixture.agentic.fail"}),
    );
    let finished = finish(&services, serde_json::to_value(submitted.value).unwrap());
    let answer = invoke(
        &services,
        "agentic.run",
        json!({"operation":"jobs.cancel","args":{"jobId":finished["jobId"]}}),
    );
    let answer = serde_json::to_value(answer.value).unwrap();
    assert_eq!(answer["status"], "failed");
    assert_eq!(answer["cancellationRequested"], false);
    assert!(!invoke(
        &services,
        "agentic.run",
        json!({"operation":"jobs.cancel","args":{"jobId":"no-such-job"}}),
    )
    .is_success());
    services.shutdown_with_host();
}
