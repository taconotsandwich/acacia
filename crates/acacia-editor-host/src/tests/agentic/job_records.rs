use super::*;
use crate::session_thread::SessionThread;
use std::time::{Duration, Instant};

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn start_on(root: &std::path::Path) -> SessionThread {
    let root = root.display().to_string();
    SessionThread::spawn_services(move || {
        let mut state = EditorState::default();
        state.set_project("Records", root, "Loaded");
        state.new_world("assets/worlds/main.acacia");
        Rc::try_unwrap(fixture_with(state)).map_err(|_| "Fixture retained the services".into())
    })
    .unwrap()
}

fn dispatch(owner: &SessionThread, api: &str, arguments: Value) -> Value {
    let response = owner
        .handle()
        .dispatch(acacia_editor_protocol::agentic::request(api, arguments).unwrap());
    assert!(response.is_success(), "{response:?}");
    serde_json::to_value(response.value).unwrap()
}

#[test]
fn a_finished_job_outlives_its_session() {
    let project = project();
    let first = start_on(project.path());
    let id = dispatch(
        &first,
        "run",
        json!({"operation":"Fixture.Editor.Session.Create","args":{"name":"Kept"}}),
    )["jobId"]
        .clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    let finished = loop {
        let job = dispatch(&first, "observe", json!({"jobId":id}))["job"].clone();
        if job["status"] == "succeeded" {
            break job;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(finished["queuedAtMs"].as_u64().is_some_and(|ms| ms > 0), "{finished}");
    assert!(finished["startedAtMs"].as_u64().is_some(), "{finished}");
    assert!(
        finished["durationMs"].as_f64().is_some_and(|ms| ms >= 0.0),
        "{finished}"
    );
    first.stop().unwrap();

    let second = start_on(project.path());
    let read = dispatch(&second, "observe", json!({"jobId":id}))["job"].clone();
    assert_eq!(read, finished);
    assert_eq!(
        dispatch(
            &second,
            "run",
            json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":id}})
        ),
        finished,
        "cancelling another session's finished job only reports it"
    );
    second.stop().unwrap();
}

#[test]
fn a_store_that_cannot_be_written_does_not_stop_the_work() {
    let project = project();
    std::fs::write(project.path().join(".acacia"), "in the way").unwrap();
    let owner = start_on(project.path());
    let id = dispatch(
        &owner,
        "run",
        json!({"operation":"Fixture.Editor.Session.Create","args":{"name":"Anyway"}}),
    )["jobId"]
        .clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let job = dispatch(&owner, "observe", json!({"jobId":id}))["job"].clone();
        if job["status"] == "succeeded" {
            break;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    }
    owner.stop().unwrap();
}
