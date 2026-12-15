use super::*;
use crate::agentic::Board;
use crate::session_thread::SessionThread;
use acacia_editor_protocol::agentic::{AgenticJob, AgenticJobStatus};
use std::time::{Duration, Instant};

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn job(board: &Board, sequence: u64, status: AgenticJobStatus) -> AgenticJob {
    AgenticJob {
        job_id: format!("{}:{sequence}", board.events().id()),
        status,
        cancellation_requested: false,
        result: None,
        queued_at_ms: 0,
        started_at_ms: None,
        duration_ms: None,
    }
}

#[test]
fn a_job_duration_reads_back_from_the_job_store_unchanged() {
    let duration = crate::agentic::jobs::duration_ms(Duration::from_nanos(1_969_479_123));
    assert_eq!(duration, 1969.479);
    let stored = serde_json::to_vec(&duration).unwrap();
    assert_eq!(serde_json::from_slice::<f64>(&stored).unwrap(), duration);
}

fn observe(board: &Board, project: &tempfile::TempDir, id: &str) -> Result<Value, AgenticError> {
    board
        .observe(
            ObserveArguments {
                job_id: Some(id.to_owned()),
                ..Default::default()
            },
            Some(project.path()),
        )
        .map(|page| page["job"].clone())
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
        "agentic.run",
        json!({"operation":"fixture.agentic.create","args":{"name":"Kept"}}),
    )["jobId"]
        .clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    let finished = loop {
        let job = dispatch(&first, "agentic.observe", json!({"jobId":id}))["job"].clone();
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
    let read = dispatch(&second, "agentic.observe", json!({"jobId":id}))["job"].clone();
    assert_eq!(read, finished);
    assert_eq!(
        dispatch(
            &second,
            "agentic.run",
            json!({"operation":"jobs.cancel","args":{"jobId":id}})
        ),
        finished,
        "cancelling another session's finished job only reports it"
    );
    second.stop().unwrap();
}

#[test]
fn an_unfinished_job_of_a_dead_session_is_interrupted_and_of_a_live_one_is_not() {
    let project = project();
    let owner = Board::default();
    let unfinished = job(&owner, 1, AgenticJobStatus::Running);
    let id = unfinished.job_id.clone();
    owner.post(unfinished, Some(project.path()));

    let other = Board::default();
    assert_eq!(observe(&other, &project, &id).unwrap()["status"], "running");

    drop(owner);
    assert_eq!(observe(&other, &project, &id).unwrap()["status"], "interrupted");
}

#[test]
fn cancelling_a_running_job_persists_cancellation_to_the_job_store() {
    let project = project();
    let owner = Board::default();
    let unfinished = job(&owner, 1, AgenticJobStatus::Running);
    let id = unfinished.job_id.clone();
    owner.post(unfinished, Some(project.path()));

    let cancelled = owner.cancel(&id, Some(project.path())).unwrap();
    assert_eq!(cancelled["cancellationRequested"], true);

    let other = Board::default();
    let persisted = observe(&other, &project, &id).unwrap();
    assert_eq!(persisted["cancellationRequested"], true);
}

#[test]
fn a_job_id_cannot_name_a_path_outside_the_store() {
    let project = project();
    std::fs::write(project.path().join("7.json"), "{}").unwrap();
    let board = Board::default();
    for id in ["../../../../7.json", "../../../..:7", "not-a-session:7"] {
        let error = observe(&board, &project, id).unwrap_err();
        assert_eq!(error.code, "missing_job", "{id}");
    }
}

#[test]
fn forgetting_a_job_removes_its_record_and_old_sessions_are_pruned() {
    let project = project();
    let board = Board::default();
    let finished = job(&board, 1, AgenticJobStatus::Succeeded);
    let id = finished.job_id.clone();
    board.post(finished, Some(project.path()));
    board.forget(&id);
    assert_eq!(observe(&board, &project, &id).unwrap_err().code, "missing_job");

    let sessions = || {
        std::fs::read_dir(project.path().join(".acacia/editor/jobs"))
            .unwrap()
            .count()
    };
    for _ in 0..24 {
        let ended = Board::default();
        ended.post(job(&ended, 1, AgenticJobStatus::Succeeded), Some(project.path()));
    }
    // The 16 ended sessions kept, this live one, and the one that just ended
    // after the last pruning.
    assert!(sessions() <= 18, "{}", sessions());
    assert_eq!(
        observe(&board, &project, &job(&board, 1, AgenticJobStatus::Running).job_id)
            .unwrap_err()
            .code,
        "missing_job"
    );
}

#[test]
fn a_store_that_cannot_be_written_does_not_stop_the_work() {
    let project = project();
    std::fs::write(project.path().join(".acacia"), "in the way").unwrap();
    let owner = start_on(project.path());
    let id = dispatch(
        &owner,
        "agentic.run",
        json!({"operation":"fixture.agentic.create","args":{"name":"Anyway"}}),
    )["jobId"]
        .clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let job = dispatch(&owner, "agentic.observe", json!({"jobId":id}))["job"].clone();
        if job["status"] == "succeeded" {
            break;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    }
    owner.stop().unwrap();
}
