use super::*;
use crate::session_thread::{SessionHandle, SessionThread};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Hold the session thread until the returned sender is used or dropped.
fn hold(handle: &SessionHandle) -> (mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (entered_tx, entered) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let handle = handle.clone();
    let held = std::thread::spawn(move || {
        handle.with_services(move |_| {
            entered_tx.send(()).unwrap();
            let _ = released.recv();
        });
    });
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    (release, held)
}

/// The job `id` once it is over.
fn settled(stream: &mut UnixStream, id: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let job = exchange(stream, "observe", json!({"jobId":id}))["job"].clone();
        if !matches!(job["status"].as_str(), Some("queued" | "running")) {
            return job;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn exchange(stream: &mut UnixStream, api: &str, arguments: Value) -> Value {
    let request = acacia_editor_protocol::agentic::request(api, arguments).unwrap();
    writeln!(stream, "{}", acacia_editor_protocol::encode_request(&request).unwrap()).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    let response = acacia_editor_protocol::decode_response(&line).unwrap();
    assert!(response.is_success(), "{response:?}");
    serde_json::to_value(response.value).unwrap()
}

#[test]
fn a_stuck_session_still_observes_and_cancels_over_its_socket() {
    let owner =
        SessionThread::spawn_services(|| Rc::try_unwrap(fixture()).map_err(|_| "Fixture retained the services".into()))
            .unwrap();
    let handle = owner.handle();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("stuck.sock");
    let control = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let before = handle.read().snapshot.nodes.len();
    let submitted = exchange(
        &mut stream,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.Pending"},
            {"operation":"Fixture.Editor.Session.Create","args":{"name":"Never"}}
        ]}),
    );
    let id = submitted["jobId"].clone();

    let (release, held) = hold(&handle);

    // A request reaching the session thread would wait out its 10 second
    // deadline here, and fail.
    let asked = Instant::now();
    let observed = exchange(&mut stream, "observe", json!({"jobId":id}));
    assert_eq!(observed["job"]["cancellationRequested"], false);
    let cancelled = exchange(
        &mut stream,
        "run",
        json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":id}}),
    );
    assert_eq!(cancelled["jobId"], id);
    assert_eq!(cancelled["cancellationRequested"], true);
    assert!(asked.elapsed() < Duration::from_secs(5));

    release.send(()).unwrap();
    held.join().unwrap();
    let job = settled(&mut stream, &id);
    assert_eq!(job["status"], "cancelled", "{job}");
    assert_eq!(handle.read().snapshot.nodes.len(), before);
    drop(stream);
    drop(control);
    owner.stop().unwrap();
}

#[test]
fn every_off_thread_route_answers_over_the_socket_while_the_session_thread_is_busy() {
    use routes::api::{
        EDITOR_SESSION_CLOSE, EDITOR_SESSION_JOBS_CANCEL, EDITOR_SESSION_STATUS, PROJECT_JOBS_READ_ARTIFACT,
    };

    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("game");
    std::fs::create_dir(&project).unwrap();
    let root = project.display().to_string();
    let owner = SessionThread::spawn_services({
        let root = root.clone();
        move || {
            let mut state = EditorState::default();
            state.set_project("Busy", root, "Loaded");
            state.new_world("assets/worlds/main.acacia");
            Rc::try_unwrap(fixture_with(state)).map_err(|_| "Fixture retained the services".into())
        }
    })
    .unwrap();
    let handle = owner.handle();
    let path = temp.path().join("busy.sock");
    let control = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let large = exchange(&mut stream, "run", json!({"operation":"Fixture.Editor.Session.Large"}));
    let artifact = settled(&mut stream, &large["jobId"])["result"]["artifact"].clone();
    let pending = exchange(
        &mut stream,
        "run",
        json!({"operation":"Fixture.Editor.Session.Pending"}),
    )["jobId"]
        .clone();

    let (release, held) = hold(&handle);
    // A request reaching the session thread would wait out its 10 second
    // deadline here, and fail.
    let asked = Instant::now();
    let mut answered = Vec::new();
    for spec in routes::route_specs().filter(|spec| spec.off_thread) {
        let args = match spec.api {
            EDITOR_SESSION_JOBS_CANCEL => json!({"jobId":pending}),
            PROJECT_JOBS_READ_ARTIFACT => json!({"artifact":artifact,"maxBytes":16}),
            _ => json!({}),
        };
        let job = exchange(&mut stream, "run", json!({"operation":spec.api,"args":args}));
        let value = &job["result"]["value"];
        match spec.api {
            EDITOR_SESSION_JOBS_CANCEL => {
                assert_eq!(job["jobId"], pending, "cancelling answers with the job it cancels");
                assert_eq!(job["cancellationRequested"], true, "{job}");
            }
            PROJECT_JOBS_READ_ARTIFACT => {
                assert_eq!(value["text"], r#"{"value":"acacia"#, "{job}");
                assert_eq!(value["nextOffset"], 16, "{job}");
            }
            EDITOR_SESSION_STATUS => {
                assert_eq!(value["mode"], "headless", "{job}");
                assert_eq!(value["project"], root, "{job}");
            }
            EDITOR_SESSION_CLOSE => assert_eq!(*value, json!({"closing":true}), "{job}"),
            other => panic!("{other} answers off the session thread without a check here"),
        }
        answered.push(spec.api);
    }
    assert!(asked.elapsed() < Duration::from_secs(5));
    answered.sort_unstable();
    assert_eq!(
        answered,
        [
            EDITOR_SESSION_CLOSE,
            EDITOR_SESSION_JOBS_CANCEL,
            EDITOR_SESSION_STATUS,
            PROJECT_JOBS_READ_ARTIFACT
        ]
    );

    release.send(()).unwrap();
    held.join().unwrap();
    assert_eq!(settled(&mut stream, &pending)["status"], "cancelled");
    drop(stream);
    drop(control);
    owner.stop().unwrap();
}

#[test]
fn a_built_in_tool_told_a_revision_answers_on_the_session_thread_that_knows_it() {
    let services = fixture();
    // Events are sampled as a request is delivered.
    invoke(&services, "list", json!({"limit":1}));
    let revision = status(&services)["worldRevision"].as_u64().unwrap();
    let run = |arguments: Value| {
        let submitted = invoke(&services, "run", arguments);
        assert!(submitted.is_success(), "{submitted:?}");
        finish(&services, serde_json::to_value(submitted.value).unwrap())
    };
    for arguments in [json!({}), json!({"atomic":true})] {
        let guarded = |revision: u64| {
            let mut arguments = arguments.clone();
            arguments["operation"] = json!(routes::api::EDITOR_SESSION_STATUS);
            arguments["expectRevision"] = json!(revision);
            run(arguments)
        };
        let current = guarded(revision);
        assert_eq!(current["status"], "succeeded", "{current}");
        let old = guarded(revision + 1);
        assert_eq!(old["status"], "failed", "{old}");
        assert!(old.to_string().contains("conflict"), "{old}");
    }
    services.shutdown_with_host();
}

#[test]
fn a_built_in_tool_refuses_arguments_its_spec_does_not_declare() {
    let services = fixture();
    let cancel = routes::api::EDITOR_SESSION_JOBS_CANCEL;
    for args in [json!({}), json!({"jobId":7}), json!({"jobId":"any","force":true})] {
        for refused in [
            invoke(&services, "run", json!({"operation":cancel,"args":args})),
            invoke(&services, "run", json!({"batch":[{"operation":cancel,"args":args}]})),
        ] {
            assert!(!refused.is_success(), "{args}");
            let value = serde_json::to_value(refused.value).unwrap();
            assert_eq!(value["error"]["code"], "invalid_arguments", "{args}: {value}");
        }
        let refused = invoke(&services, cancel, args.clone());
        assert_eq!(
            refused.error.map(|error| error.kind),
            Some(EditorHostErrorKind::InvalidArguments),
            "{args}"
        );
    }
    services.shutdown_with_host();
}

#[test]
fn cancelling_a_finished_job_only_reports_it() {
    let services = fixture();
    let submitted = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Fail"}));
    let finished = finish(&services, serde_json::to_value(submitted.value).unwrap());
    let answer = invoke(
        &services,
        "run",
        json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":finished["jobId"]}}),
    );
    let answer = serde_json::to_value(answer.value).unwrap();
    assert_eq!(answer["status"], "failed");
    assert_eq!(answer["cancellationRequested"], false);
    assert!(
        !invoke(
            &services,
            "run",
            json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":"no-such-job"}}),
        )
        .is_success()
    );
    services.shutdown_with_host();
}

fn status(services: &Rc<EditorServices>) -> Value {
    let answer = invoke(services, "run", json!({"operation":"Acacia.Editor.Session.Status"}));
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
    assert_eq!(status_of["project"], Value::Null);
    assert_eq!(status_of["pid"], std::process::id());
    services.shutdown_with_host();

    let project = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Status", project.path().display().to_string(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let services = fixture_with(state);
    let ready = status(&services);
    assert_eq!(ready["ready"], true, "{ready}");
    assert_eq!(ready["project"], project.path().display().to_string());
    assert_eq!(ready["play"], "Stopped");
    assert_eq!(ready["activeJobs"], 0);

    // An invocation does not hold the session back, a build does.
    let pending = invoke(&services, "run", json!({"operation":"Fixture.Editor.Session.Pending"}));
    assert_eq!(status(&services)["ready"], true);
    let build = services
        .session()
        .borrow_mut()
        .enqueue_job(acacia_editor::session::EditorJobKind::BuildScripts, "Build scripts");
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
        "run",
        json!({
            "operation": "Acacia.Editor.Session.Jobs.Cancel",
            "args": { "jobId": serde_json::to_value(pending.value).unwrap()["jobId"] }
        }),
    );
    finish(&services, serde_json::to_value(job.value).unwrap());
    let matched = invoke(
        &services,
        "run",
        json!({
            "batch": [{"operation": "Fixture.Editor.Session.Create", "args": {"name": "Fresh"}}],
            "expectRevision": revision
        }),
    );
    let matched = finish(&services, serde_json::to_value(matched.value).unwrap());
    assert_eq!(matched["status"], "succeeded", "{matched}");
    services.shutdown_with_host();
}

#[test]
fn a_session_is_idle_only_with_no_request_and_no_work() {
    let owner =
        SessionThread::spawn_services(|| Rc::try_unwrap(fixture()).map_err(|_| "Fixture retained the services".into()))
            .unwrap();
    let handle = owner.handle();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("idle.sock");
    let control = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let rest = Duration::from_millis(200);

    let ask = json!({"operation":routes::api::EDITOR_SESSION_STATUS});
    exchange(&mut stream, "run", ask.clone());
    std::thread::sleep(rest);
    assert!(handle.idle_for().unwrap() >= rest);

    exchange(&mut stream, "run", ask);
    assert!(handle.idle_for().unwrap() < rest, "a request resets it");

    exchange(
        &mut stream,
        "run",
        json!({"operation":"Fixture.Editor.Session.Pending"}),
    );
    std::thread::sleep(rest);
    assert!(handle.idle_for().unwrap() < rest, "work under way is not idle");

    drop(control);
    owner.stop().unwrap();
}
