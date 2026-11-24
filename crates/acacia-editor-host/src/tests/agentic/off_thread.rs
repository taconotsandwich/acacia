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
    let status = exchange(
        &mut stream,
        "agentic.run",
        json!({"operation":"session.status"}),
    );
    assert_eq!(status["result"]["value"]["mode"], "headless", "{status}");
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
    assert!(
        !invoke(
            &services,
            "agentic.run",
            json!({"operation":"jobs.cancel","args":{"jobId":"no-such-job"}}),
        )
        .is_success()
    );
    services.shutdown_with_host();
}

fn status(services: &Rc<EditorServices>) -> Value {
    let answer = invoke(
        services,
        "agentic.run",
        json!({"operation":"session.status"}),
    );
    assert!(answer.is_success(), "{answer:?}");
    let job = serde_json::to_value(answer.value).unwrap();
    assert_eq!(job["status"], "succeeded", "nothing to wait for");
    job["result"]["value"].clone()
}

#[test]
fn session_status_says_when_the_session_can_take_work() {
    let services = fixture();
    let status_of = status(&services);
    assert_eq!(status_of["projectOpen"], false);
    assert_eq!(status_of["ready"], false, "no project is open");
    services.shutdown_with_host();

    let project = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Status", project.path().display().to_string(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let services = fixture_with(state);
    let ready = status(&services);
    assert_eq!(ready["ready"], true, "{ready}");
    assert_eq!(ready["play"], "Stopped");
    assert_eq!(ready["activeJobs"], 0);

    // An invocation does not hold the session back, a build does.
    let pending = invoke(
        &services,
        "agentic.run",
        json!({"operation":"fixture.agentic.pending"}),
    );
    assert_eq!(status(&services)["ready"], true);
    let build = services.session().borrow_mut().enqueue_job(
        acacia_editor::session::EditorJobKind::BuildScripts,
        "Build scripts",
    );
    let busy = status(&services);
    assert_eq!(busy["ready"], false, "{busy}");
    assert_eq!(busy["activeJobs"], 1);
    services.session().borrow_mut().cancel_job(build);

    services
        .session()
        .borrow_mut()
        .set_script_reload_state(acacia_editor::session::ScriptReloadState::Reloading);
    let reloading = status(&services);
    assert_eq!(reloading["ready"], false, "{reloading}");
    assert_eq!(reloading["scripts"], "Reloading");

    // The revision here is the one expectRevision compares.
    let revision = reloading["worldRevision"].clone();
    let job = invoke(
        &services,
        "agentic.run",
        json!({"operation":"jobs.cancel","args":{"jobId":serde_json::to_value(pending.value).unwrap()["jobId"]}}),
    );
    finish(&services, serde_json::to_value(job.value).unwrap());
    let matched = invoke(
        &services,
        "agentic.run",
        json!({"batch":[{"operation":"fixture.agentic.create","args":{"name":"Fresh"}}],"expectRevision":revision}),
    );
    let matched = finish(&services, serde_json::to_value(matched.value).unwrap());
    assert_eq!(matched["status"], "succeeded", "{matched}");
    services.shutdown_with_host();
}

#[test]
fn a_session_is_idle_only_with_no_request_and_no_work() {
    let owner = SessionThread::spawn_services(|| {
        Rc::try_unwrap(fixture()).map_err(|_| "Fixture retained the services".into())
    })
    .unwrap();
    let handle = owner.handle();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("idle.sock");
    let control = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let rest = Duration::from_millis(200);

    exchange(&mut stream, "agentic.session", json!({}));
    std::thread::sleep(rest);
    assert!(handle.idle_for().unwrap() >= rest);

    exchange(&mut stream, "agentic.session", json!({}));
    assert!(handle.idle_for().unwrap() < rest, "a request resets it");

    exchange(
        &mut stream,
        "agentic.run",
        json!({"operation":"fixture.agentic.pending"}),
    );
    std::thread::sleep(rest);
    assert!(
        handle.idle_for().unwrap() < rest,
        "work under way is not idle"
    );

    drop(control);
    owner.stop().unwrap();
}
