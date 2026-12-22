use super::*;
use std::{
    fs::FileTimes,
    time::{Duration, SystemTime},
};

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn job(board: &JobBoard, sequence: u64, status: JobStatus) -> Job {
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

fn observe(board: &JobBoard, project: &tempfile::TempDir, id: &str) -> Result<Value, RouteError> {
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

#[test]
fn an_unfinished_job_of_a_dead_session_is_interrupted_and_of_a_live_one_is_not() {
    let project = project();
    let owner = JobBoard::default();
    let unfinished = job(&owner, 1, JobStatus::Running);
    let id = unfinished.job_id.to_string();
    owner.post(unfinished, Some(project.path()));

    let other = JobBoard::default();
    assert_eq!(observe(&other, &project, &id).unwrap()["status"], "running");

    drop(owner);
    assert_eq!(observe(&other, &project, &id).unwrap()["status"], "interrupted");
}

#[test]
fn what_a_job_does_once_the_records_are_closed_leaves_it_interrupted() {
    let project = project();
    let owner = JobBoard::default();
    let running = job(&owner, 1, JobStatus::Running);
    let id = running.job_id.to_string();
    owner.post(running, Some(project.path()));
    owner.close_records();

    let mut ended = job(&owner, 1, JobStatus::Cancelled);
    ended.result = Some(json!({"value":1}));
    owner.post(ended, Some(project.path()));
    assert_eq!(owner.spill(&id, 1, "whole", Some(project.path())), None);
    assert_eq!(owner.job(&id).unwrap().status, JobStatus::Cancelled);
    let recorded = JobStore::read(project.path(), &id).unwrap();
    assert_eq!((recorded.status, recorded.result), (JobStatus::Interrupted, None));
}

#[test]
fn cancelling_a_running_job_persists_cancellation_to_the_job_store() {
    let project = project();
    let owner = JobBoard::default();
    let unfinished = job(&owner, 1, JobStatus::Running);
    let id = unfinished.job_id.to_string();
    owner.post(unfinished, Some(project.path()));
    assert!(owner.has_unfinished() && !owner.cancel_requested(&id));

    let cancelled = owner.cancel(&id, Some(project.path())).unwrap();
    assert_eq!(cancelled["cancellationRequested"], true);
    assert!(owner.cancel_requested(&id));

    let other = JobBoard::default();
    let persisted = observe(&other, &project, &id).unwrap();
    assert_eq!(persisted["cancellationRequested"], true);

    owner.post(job(&owner, 1, JobStatus::Succeeded), Some(project.path()));
    assert!(!owner.has_unfinished());
    let ended = observe(&other, &project, &id).unwrap();
    assert_eq!(
        (&ended["status"], &ended["cancellationRequested"]),
        (&json!("succeeded"), &json!(true)),
        "a post keeps the cancellation"
    );
}

/// Every job is a new chance for another thread to look between the two.
#[test]
fn an_end_another_thread_sees_is_on_disk() {
    let project = project();
    let board = JobBoard::default();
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
fn progress_alone_is_shown_and_not_recorded() {
    let project = project();
    let board = JobBoard::default();
    let mut running = job(&board, 1, JobStatus::Running);
    let id = running.job_id.to_string();
    board.post(running.clone(), Some(project.path()));
    running.progress_percent = 40;
    board.post(running, Some(project.path()));
    assert_eq!(observe(&board, &project, &id).unwrap()["progressPercent"], 40);
    assert_eq!(JobStore::read(project.path(), &id).unwrap().progress_percent, 0);
    board.record(&id, Some(project.path()));
    assert_eq!(JobStore::read(project.path(), &id).unwrap().progress_percent, 40);
}

#[test]
fn a_session_tells_how_its_jobs_get_on() {
    let board = JobBoard::default();
    board.progressed("job", 50, "Halfway");
    board.step_ended("job", 1, true);
    board.ended("job", JobStatus::Succeeded);
    let page = board.observe(ObserveArguments::default(), None).unwrap();
    let told: Vec<_> = page["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| (event["topic"].as_str().unwrap(), &event["data"]))
        .collect();
    assert_eq!(
        told,
        [
            (
                "job.progress",
                &json!({"jobId":"job","progressPercent":50,"message":"Halfway"})
            ),
            ("operation.completed", &json!({"jobId":"job","step":1,"success":true})),
            ("job.completed", &json!({"jobId":"job","status":"succeeded"})),
        ]
    );
    assert!(board.gave(page["cursor"].as_str().unwrap()));
    assert!(!JobBoard::default().gave(page["cursor"].as_str().unwrap()));
    assert!(!board.gave("job"));
}

#[test]
fn a_job_id_cannot_name_a_path_outside_the_store() {
    let project = project();
    std::fs::write(project.path().join("7.json"), "{}").unwrap();
    let board = JobBoard::default();
    for id in ["../../../../7.json", "../../../..:7", "not-a-session:7"] {
        let error = observe(&board, &project, id).unwrap_err();
        assert_eq!(error.code, "missing_job", "{id}");
    }
}

#[test]
fn forgetting_a_job_removes_its_record_and_old_sessions_are_pruned() {
    let project = project();
    let board = JobBoard::default();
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
        let ended = JobBoard::default();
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
