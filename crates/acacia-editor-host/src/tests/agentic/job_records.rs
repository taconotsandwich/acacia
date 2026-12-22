use super::*;
use crate::agentic::Board;
use crate::session_thread::SessionThread;
use acacia_editor_protocol::jobs::{Job, JobId, JobStatus, JobStore};
use std::fs::FileTimes;
use std::time::{Duration, Instant, SystemTime};

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn job(board: &Board, sequence: u64, status: JobStatus) -> Job {
    Job {
        job_id: JobId::new(board.events().id(), sequence),
        label: "Build Scripts".into(),
        status,
        progress_percent: 0,
        message: "Running Build Scripts.".into(),
        cancellation_requested: false,
        result: None,
        queued_at_ms: 0,
        started_at_ms: None,
        duration_ms: None,
    }
}

fn observe(board: &Board, project: &tempfile::TempDir, id: &str) -> Result<Value, RouteError> {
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
fn an_unfinished_job_of_a_dead_session_is_interrupted_and_of_a_live_one_is_not() {
    let project = project();
    let owner = Board::default();
    let unfinished = job(&owner, 1, JobStatus::Running);
    let id = unfinished.job_id.to_string();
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
    let unfinished = job(&owner, 1, JobStatus::Running);
    let id = unfinished.job_id.to_string();
    owner.post(unfinished, Some(project.path()));

    let cancelled = owner.cancel(&id, Some(project.path())).unwrap();
    assert_eq!(cancelled["cancellationRequested"], true);

    let other = Board::default();
    let persisted = observe(&other, &project, &id).unwrap();
    assert_eq!(persisted["cancellationRequested"], true);
}

/// Every job is a new chance for another thread to look between the two.
#[test]
fn an_end_another_thread_sees_is_on_disk() {
    let project = project();
    let board = Board::default();
    for sequence in 1..=200 {
        let running = job(&board, sequence, JobStatus::Running);
        let id = running.job_id.to_string();
        board.post(running, Some(project.path()));
        std::thread::scope(|threads| {
            let reader = threads.spawn(|| {
                while observe(&board, &project, &id).unwrap()["status"] == "running" {}
                JobStore::read(project.path(), &id).expect("the job's record").status
            });
            board.post(job(&board, sequence, JobStatus::Succeeded), Some(project.path()));
            assert_eq!(reader.join().unwrap(), JobStatus::Succeeded);
        });
    }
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
    let finished = job(&board, 1, JobStatus::Succeeded);
    let id = finished.job_id.to_string();
    board.post(finished, Some(project.path()));
    board.forget(&id);
    assert_eq!(observe(&board, &project, &id).unwrap_err().code, "missing_job");

    let sessions = || {
        std::fs::read_dir(project.path().join(".acacia/editor/jobs"))
            .unwrap()
            .map(|session| session.unwrap().path())
            .collect::<Vec<_>>()
    };
    let end_a_session = || {
        let ended = Board::default();
        ended.post(job(&ended, 1, JobStatus::Succeeded), Some(project.path()));
    };
    for _ in 0..24 {
        end_a_session();
    }
    assert_eq!(sessions().len(), 25, "every session of the last day and this live one");
    let two_days_ago = SystemTime::now() - Duration::from_secs(2 * 24 * 60 * 60);
    for session in sessions() {
        std::fs::set_times(session, FileTimes::new().set_modified(two_days_ago)).unwrap();
    }
    end_a_session();
    // The 16 ended sessions kept, this live one, and the one that ended after
    // it pruned the rest.
    assert_eq!(sessions().len(), 18);
    assert_eq!(
        observe(&board, &project, job(&board, 1, JobStatus::Running).job_id.as_str())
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
