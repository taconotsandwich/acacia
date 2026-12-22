use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    sync::{Mutex, mpsc},
};

use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostValue, agentic,
    editor_lock::{EditorEndpoint, EditorPresence, HostMode},
    encode_response,
    jobs::{JobId, JobStatus},
    routes::route_specs,
};

use super::*;

const SESSION: &str = "0d8f5f2e-6c1b-4f0a-9a55-3f4a1c2b7e90";
/// The id of [`job`].
const JOB: &str = "0d8f5f2e-6c1b-4f0a-9a55-3f4a1c2b7e90:7";

pub(super) fn project() -> tempfile::TempDir {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    tempfile::tempdir().unwrap()
}

fn one(operation: &str) -> RunArguments {
    RunArguments {
        operation: Some(operation.to_owned()),
        ..Default::default()
    }
}

fn batch(operations: &[&str]) -> RunArguments {
    let calls: Vec<Value> = operations
        .iter()
        .map(|operation| json!({"operation": operation}))
        .collect();
    serde_json::from_value(json!({"batch": calls})).unwrap()
}

fn place(run: &RunArguments) -> Place {
    destination(run).unwrap().place
}

fn refusal(run: &RunArguments) -> RouteError {
    destination(run).unwrap_err()
}

fn refused(sent: Result<Option<Job>, CliError>) -> RouteError {
    match sent {
        Err(CliError::RouteRefused(error)) => error,
        other => panic!("not refused: {other:?}"),
    }
}

/// An editor of `project`, on a thread, that answers each request but the
/// question which session it is with what `answer` makes of it. A `None` closes
/// the editor. Answers what `body` does, and the requests.
pub(super) fn with_editor<T>(
    project: &Path,
    mut answer: impl FnMut(&Value) -> Option<EditorHostResponse> + Send,
    body: impl FnOnce() -> T,
) -> (T, Vec<Value>) {
    let presence = EditorPresence::open(project, HostMode::Live).unwrap();
    let socket = project.join("editor.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    presence
        .answer_on(Some(EditorEndpoint {
            session: SESSION.into(),
            socket: socket.clone(),
        }))
        .unwrap();
    let requests = Mutex::new(Vec::new());
    let status = json!({"result":{"value":{"session":SESSION,"mode":"live","project":project}}});
    let (closing, closed) = mpsc::channel::<()>();
    let done = std::thread::scope(|scope| {
        let requests = &requests;
        scope.spawn(move || {
            let _presence = presence;
            for connection in listener.incoming() {
                if closed.try_recv() != Err(mpsc::TryRecvError::Empty) {
                    return;
                }
                let mut connection = BufReader::new(connection.unwrap());
                let mut line = String::new();
                while connection.read_line(&mut line).unwrap() > 0 {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    line.clear();
                    let reply = if request["arguments"]["operation"] == api::EDITOR_SESSION_STATUS {
                        value(status.clone())
                    } else {
                        let reply = answer(&request);
                        requests.lock().unwrap().push(request);
                        match reply {
                            Some(reply) => reply,
                            None => return,
                        }
                    };
                    let reply = format!("{}\n", encode_response(&reply).unwrap());
                    connection.get_mut().write_all(reply.as_bytes()).unwrap();
                }
            }
        });
        let done = body();
        drop(closing);
        let _ = std::os::unix::net::UnixStream::connect(&socket);
        done
    });
    std::fs::remove_file(&socket).unwrap();
    (done, requests.into_inner().unwrap())
}

pub(super) fn value(value: Value) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::from_json(value)))
}

fn job(status: JobStatus, result: Option<Value>) -> Job {
    Job {
        job_id: JobId::new(SESSION, 7),
        label: "fixture".into(),
        status,
        progress_percent: 0,
        message: format!("{status:?} fixture."),
        cancellation_requested: false,
        result,
        queued_at_ms: 1,
        started_at_ms: None,
        duration_ms: None,
    }
}

/// The editor's page about `job` with news of it and of another job.
fn page(job: &Job, news: &str) -> EditorHostResponse {
    value(json!({
        "events": [
            {"type":"job.progress","data":{"jobId":JobId::new(SESSION, 8),"message":"Another job"}},
            {"type":"job.progress","data":{"jobId":job.job_id,"message":news}},
        ],
        "cursor": format!("{SESSION}:{news}"),
        "job": job,
    }))
}

fn follow_job(project: &Path, cancellation: &AtomicBool) -> Result<Job, CliError> {
    run_elsewhere(Some(project), &one(api::PROJECT_CHECK), cancellation).map(Option::unwrap)
}

#[test]
fn each_scope_has_its_place() {
    let _registry = project();
    for spec in route_specs().filter(|spec| spec.agent) {
        let expected = match spec.scope {
            RouteScope::Launcher => Place::Here,
            RouteScope::Project => Place::Project,
            RouteScope::Session | RouteScope::Window => Place::Editor,
        };
        assert_eq!(place(&one(spec.api)), expected, "{}", spec.api);
    }
    assert_eq!(place(&one(api::LAUNCHER_FOCUS)), Place::LauncherApp);
    assert_eq!(place(&one("Game.Tools.Paint")), Place::Editor);
}

#[test]
fn a_batch_runs_in_one_place() {
    let _registry = project();
    let session = api::EDITOR_SESSION_STATUS;
    let launcher = api::LAUNCHER_PROJECTS_LIST;
    for (operations, expected) in [
        (vec![api::PROJECT_CHECK, api::PROJECT_DOCTOR], Place::Project),
        (vec![launcher, api::LAUNCHER_SETTINGS_GET], Place::Here),
        (vec![api::PROJECT_CHECK, session], Place::Editor),
        (vec![session, api::PROJECT_CHECK], Place::Editor),
        (vec![session, "Game.Tools.Paint"], Place::Editor),
    ] {
        let destination = destination(&batch(&operations)).unwrap();
        assert_eq!(destination.place, expected, "{operations:?}");
        assert_eq!(destination.not_in_editor, None, "{operations:?}");
    }
    for operations in [
        vec![launcher, session],
        vec![session, launcher],
        vec![api::PROJECT_CHECK, session, launcher],
        vec![api::LAUNCHER_FOCUS, launcher],
        vec![api::LAUNCHER_FOCUS, session],
        vec![api::PROJECT_CHECK, api::LAUNCHER_FOCUS],
    ] {
        let refusal = refusal(&batch(&operations));
        assert_eq!(refusal.code, "wrong_scope", "{operations:?}");
        assert!(
            operations
                .iter()
                .filter(|operation| refusal.message.contains(**operation))
                .count()
                >= 2,
            "{refusal}"
        );
    }
}

#[test]
fn launcher_and_project_routes_share_a_batch_only_while_no_editor_is_open() {
    let project = project();
    let project = project.path();
    for operations in [
        [api::LAUNCHER_PROJECTS_LIST, api::PROJECT_CHECK],
        [api::PROJECT_CHECK, api::LAUNCHER_PROJECTS_LIST],
    ] {
        let run = batch(&operations);
        assert!(
            run_elsewhere(Some(project), &run, &AtomicBool::default())
                .unwrap()
                .is_none()
        );
        let _editor = EditorPresence::open(project, HostMode::Headless).unwrap();
        let refusal = refused(run_elsewhere(Some(project), &run, &AtomicBool::default()));
        assert_eq!(refusal.code, "wrong_scope");
        assert!(
            operations.iter().all(|operation| refusal.message.contains(operation)),
            "{refusal}"
        );
    }
}

#[test]
fn only_session_steps_are_atomic_or_expect_a_revision() {
    let _registry = project();
    let atomic = |run| RunArguments { atomic: true, ..run };
    let expecting = |run| RunArguments {
        expect_revision: Some(3),
        ..run
    };
    for operation in [
        api::LAUNCHER_PROJECTS_LIST,
        api::PROJECT_CHECK,
        api::EDITOR_WINDOW_WINDOWS_REPAINT,
    ] {
        let refusal_of = |run| {
            let refusal = refusal(&run);
            assert!(refusal.message.contains(operation), "{refusal}");
            refusal.code
        };
        assert_eq!(refusal_of(atomic(one(operation))), "not_atomic");
        assert_eq!(
            refusal_of(atomic(batch(&[api::EDITOR_SESSION_STATUS, operation]))),
            "not_atomic"
        );
        assert_eq!(refusal_of(expecting(one(operation))), "invalid_arguments");
    }
    // The editor knows whether its steps can be taken back.
    assert_eq!(place(&atomic(one(api::EDITOR_SESSION_STATUS))), Place::Editor);
    assert_eq!(place(&expecting(one(api::EDITOR_SESSION_STATUS))), Place::Editor);
    assert_eq!(place(&atomic(one("Game.Tools.Paint"))), Place::Editor);
}

#[test]
fn a_reader_runs_queries_of_every_scope() {
    let _registry = project();
    let reading = |operation: &str| RunArguments {
        read_only: true,
        ..one(operation)
    };
    for query in [
        api::PROJECT_DOCTOR,
        api::LAUNCHER_PROJECTS_LIST,
        api::EDITOR_SESSION_STATUS,
    ] {
        destination(&reading(query)).unwrap();
    }
    for command in [
        api::PROJECT_BUILD,
        api::LAUNCHER_PROJECTS_REMOVE,
        api::EDITOR_SESSION_CLOSE,
    ] {
        assert_eq!(refusal(&reading(command)).code, "read_only", "{command}");
    }
}

#[test]
fn a_run_nobody_can_do_says_how_to_start_an_editor() {
    let project = project();
    let project = project.path();
    let nowhere = |project, operation| refused(run_elsewhere(project, &one(operation), &AtomicBool::default()));
    for (operation, code) in [
        (api::EDITOR_SESSION_STATUS, "wrong_scope"),
        (api::EDITOR_WINDOW_WINDOWS_REPAINT, "wrong_scope"),
        ("Game.Tools.Paint", "missing_tool"),
    ] {
        for project in [Some(project), None] {
            let refusal = nowhere(project, operation);
            assert_eq!(refusal.code, code);
            assert!(refusal.message.contains(operation), "{refusal}");
            assert!(refusal.message.contains(api::LAUNCHER_EDITOR_START), "{refusal}");
        }
        let refusal = nowhere(Some(project), operation);
        assert!(refusal.message.contains(&project.display().to_string()), "{refusal}");
    }
    let refusal = nowhere(Some(project), "Acacia.Project.Chek");
    assert!(refusal.message.contains(api::PROJECT_CHECK), "{refusal}");

    for operation in [api::PROJECT_CHECK, api::LAUNCHER_PROJECTS_LIST] {
        for project in [Some(project), None] {
            assert!(
                run_elsewhere(project, &one(operation), &AtomicBool::default())
                    .unwrap()
                    .is_none()
            );
        }
    }
}

#[test]
fn an_open_editor_is_followed_to_the_end_of_the_job() {
    let project = project();
    let project = project.path();
    let done = job(JobStatus::Succeeded, Some(json!({"value":{"checked":2}})));
    let mut pages = vec![
        page(&done, "Done"),
        page(&job(JobStatus::Running, None), "Half"),
        value(json!(job(JobStatus::Queued, None))),
    ];
    let (followed, requests) = with_editor(
        project,
        |_| pages.pop(),
        || follow_job(project, &AtomicBool::default()).unwrap(),
    );
    assert_eq!(followed, done);
    let apis: Vec<_> = requests
        .iter()
        .map(|request| request["api"].as_str().unwrap())
        .collect();
    assert_eq!(apis, [api::AGENTIC_RUN, api::AGENTIC_OBSERVE, api::AGENTIC_OBSERVE]);
    assert_eq!(requests[0]["arguments"]["operation"], api::PROJECT_CHECK);
    assert_eq!(requests[1]["arguments"]["jobId"], JOB);
    assert_eq!(requests[2]["arguments"]["cursor"], format!("{SESSION}:Half"));
}

#[test]
fn a_cancelled_run_is_cancelled_where_it_runs_and_followed_to_its_end() {
    let project = project();
    let project = project.path();
    let cancellation = AtomicBool::new(true);
    let mut pages = vec![
        page(&job(JobStatus::Cancelled, None), "Stopped"),
        page(&job(JobStatus::Running, None), "Stopping"),
        value(json!(job(JobStatus::Succeeded, None))),
        value(json!(job(JobStatus::Running, None))),
    ];
    let (followed, requests) = with_editor(project, |_| pages.pop(), || follow_job(project, &cancellation).unwrap());
    assert_eq!(followed.status, JobStatus::Cancelled);
    let cancel = json!({"operation":api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":JOB}});
    let cancels = requests.iter().filter(|request| {
        request["arguments"]["operation"] == cancel["operation"] && request["arguments"]["args"] == cancel["args"]
    });
    assert_eq!(cancels.count(), 1, "{requests:?}");
}

#[test]
fn a_result_cut_short_on_the_way_is_read_whole_from_its_record() {
    let project = project();
    let project = project.path();
    let store = JobStore::open(project, SESSION).unwrap();
    let whole = json!({"value":{"checked":2,"errors":["the rest"]}});
    let artifact = store.add_artifact(JOB, &whole.to_string()).unwrap();
    let cut = job(
        JobStatus::Succeeded,
        Some(json!({"truncated":true,"artifact":artifact,"preview":"{\"value\""})),
    );
    store.write(&cut).unwrap();
    let (followed, _) = with_editor(
        project,
        |_| Some(value(json!(cut))),
        || follow_job(project, &AtomicBool::default()).unwrap(),
    );
    assert_eq!(followed.result, Some(whole));
}

#[test]
fn the_images_of_a_result_cut_short_come_with_the_whole_of_its_text() {
    let project = project();
    let project = project.path();
    let store = JobStore::open(project, SESSION).unwrap();
    let artifact = store
        .add_artifact(JOB, &json!({"value":{"imageIndex":0,"log":"long"}}).to_string())
        .unwrap();
    let images = json!([{"pngBase64":"AAAA"}]);
    let cut = |images: &Value| {
        let result = json!({"truncated":true,"artifact":artifact,"preview":"{","images":images});
        job(JobStatus::Succeeded, Some(result))
    };
    store.write(&cut(&images)).unwrap();
    let (followed, _) = with_editor(
        project,
        |_| Some(value(json!(cut(&images)))),
        || follow_job(project, &AtomicBool::default()).unwrap(),
    );
    assert_eq!(
        followed.result,
        Some(json!({"value":{"imageIndex":0,"log":"long"},"images":images}))
    );
}

#[test]
fn a_cancel_is_answered_with_the_job_it_stopped() {
    let project = project();
    let project = project.path();
    let stopped = job(JobStatus::Running, None);
    let cancel = RunArguments {
        args: Some(json!({"jobId":JOB})),
        ..one(api::EDITOR_SESSION_JOBS_CANCEL)
    };
    let (answer, requests) = with_editor(
        project,
        |_| Some(value(json!(stopped))),
        || run_elsewhere(Some(project), &cancel, &AtomicBool::default()),
    );
    let answer = answer.unwrap().unwrap();
    assert_eq!(answer.status, JobStatus::Succeeded);
    assert_eq!(answer.result, Some(json!({"value":stopped})));
    assert_eq!(requests.len(), 1, "the job it stopped was followed");
}

fn look(project: Option<&Path>, args: &ObserveArguments) -> Result<Value, CliError> {
    acacia_editor_client::block_on(observe(project, args)).unwrap()
}

#[test]
fn the_open_editor_is_the_one_that_is_observed() {
    let project = project();
    let project = project.path();
    let told = page(&job(JobStatus::Running, None), "News");
    let args = ObserveArguments {
        job_id: Some(JOB.into()),
        topic: Some("job.progress".into()),
        ..Default::default()
    };
    let (seen, requests) = with_editor(project, |_| Some(told.clone()), || look(Some(project), &args).unwrap());
    assert_eq!(seen, serde_json::to_value(&told.value).unwrap());
    assert_eq!(requests[0]["api"], api::AGENTIC_OBSERVE);
    assert_eq!(requests[0]["arguments"]["topic"], "job.progress");
}

#[test]
fn without_an_editor_a_job_is_read_from_its_record() {
    let project = project();
    let project = project.path();
    let store = JobStore::open(project, SESSION).unwrap();
    store.write(&job(JobStatus::Running, None)).unwrap();
    let args = |job: &str, wait_ms| ObserveArguments {
        job_id: Some(job.into()),
        wait_ms: Some(wait_ms),
        ..Default::default()
    };
    let page = look(Some(project), &args(JOB, 0)).unwrap();
    assert_eq!(page["job"], json!(job(JobStatus::Running, None)));
    assert_eq!(page["events"], json!([]));

    let done = job(JobStatus::Succeeded, Some(json!({"value":1})));
    let page = std::thread::scope(|scope| {
        let observed = scope.spawn(|| look(Some(project), &args(JOB, 30_000)).unwrap());
        store.write(&done).unwrap();
        observed.join().unwrap()
    });
    assert_eq!(page["job"], json!(done), "the wait ends with the job");

    for (project, id) in [(Some(project), "0d8f5f2e-6c1b-4f0a-9a55-3f4a1c2b7e90:8"), (None, JOB)] {
        match look(project, &args(id, 0)) {
            Err(CliError::RouteRefused(refusal)) => assert_eq!(refusal.code, "missing_job"),
            other => panic!("{id} was found: {other:?}"),
        }
    }
    match look(Some(project), &ObserveArguments::default()) {
        Err(CliError::RouteRefused(refusal)) => {
            assert_eq!(refusal.code, "wrong_scope");
            assert!(refusal.message.contains(api::LAUNCHER_EDITOR_START), "{refusal}");
        }
        other => panic!("nobody has events to tell: {other:?}"),
    }
}

#[test]
fn a_job_whose_editor_closed_ends_as_its_record_says() {
    let project = project();
    let project = project.path();
    let running = job(JobStatus::Running, None);
    let store = JobStore::open(project, SESSION).unwrap();
    store.write(&running).unwrap();
    // The lock of the session goes with it, and nothing ends its job after that.
    let mut store = Some(store);
    let mut pages = vec![value(json!(running))];
    let (followed, _) = with_editor(
        project,
        |_| {
            let page = pages.pop();
            if page.is_none() {
                store = None;
            }
            page
        },
        || follow_job(project, &AtomicBool::default()).unwrap(),
    );
    assert_eq!(followed.status, JobStatus::Interrupted);
}

#[test]
fn what_the_editor_refuses_is_refused_with_its_code() {
    let project = project();
    let project = project.path();
    let (answer, _) = with_editor(
        project,
        |_| Some(agentic::response(Err(RouteError::new("busy", "Too many")))),
        || run_elsewhere(Some(project), &one(api::PROJECT_CHECK), &AtomicBool::default()),
    );
    assert_eq!(refused(answer), RouteError::new("busy", "Too many"));

    let (answer, _) = with_editor(
        project,
        |_| Some(EditorHostResponse::error(EditorHostErrorKind::HostFailure, "It broke")),
        || run_elsewhere(Some(project), &one(api::PROJECT_CHECK), &AtomicBool::default()),
    );
    let error = answer.unwrap_err();
    assert!(
        matches!(&error, CliError::RouteFailed { message } if message == "It broke"),
        "{error}"
    );
}
