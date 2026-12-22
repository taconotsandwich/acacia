use super::{Job, JobId, JobStatus, JobStore, duration_ms, new_session_id, run_label};
use serde_json::{Value, json};
use std::{
    fs::{self, FileTimes},
    path::Path,
    time::{Duration, SystemTime},
};

const SESSION: &str = "7a0a4f54-8b7f-4f6b-9a3a-0d4c3a1d9e11";

fn job(session: &str, sequence: u64, status: JobStatus) -> Job {
    Job {
        job_id: JobId::new(session, sequence),
        label: "Import hero.txt".into(),
        status,
        progress_percent: 40,
        message: "Importing hero.txt.".into(),
        cancellation_requested: false,
        result: None,
        queued_at_ms: 0,
        started_at_ms: None,
        duration_ms: None,
    }
}

fn page(project: &Path, args: Value) -> Result<Value, String> {
    JobStore::read_artifact(Some(project), args).map_err(|error| error.code.to_string())
}

#[test]
fn a_job_keeps_its_wire_form() {
    let mut running = job(SESSION, 3, JobStatus::Running);
    assert_eq!(
        serde_json::to_value(&running).unwrap(),
        json!({
            "jobId":format!("{SESSION}:3"),
            "label":"Import hero.txt",
            "status":"running",
            "progressPercent":40,
            "message":"Importing hero.txt.",
            "cancellationRequested":false,
            "queuedAtMs":0
        })
    );
    running.status = JobStatus::Abandoned;
    running.result = Some(json!({"value":1}));
    running.started_at_ms = Some(5);
    running.duration_ms = Some(1.5);
    assert_eq!(
        serde_json::to_value(&running).unwrap(),
        json!({
            "jobId":format!("{SESSION}:3"),
            "label":"Import hero.txt",
            "status":"abandoned",
            "progressPercent":40,
            "message":"Importing hero.txt.",
            "cancellationRequested":false,
            "result":{"value":1},
            "queuedAtMs":0,
            "startedAtMs":5,
            "durationMs":1.5
        })
    );
    let read: Job = serde_json::from_value(json!({
        "jobId":"a:1",
        "label":"Import hero.txt",
        "status":"queued",
        "progressPercent":0,
        "message":"",
        "cancellationRequested":true
    }))
    .unwrap();
    assert_eq!(
        (read.job_id.as_str(), read.status, read.queued_at_ms),
        ("a:1", JobStatus::Queued, 0)
    );
}

#[test]
fn a_job_duration_reads_back_from_the_job_store_unchanged() {
    let duration = duration_ms(Duration::from_nanos(1_969_479_123));
    assert_eq!(duration, 1969.479);
    let stored = serde_json::to_vec(&duration).unwrap();
    assert_eq!(serde_json::from_slice::<f64>(&stored).unwrap(), duration);
}

#[test]
fn only_a_job_that_can_no_longer_change_is_terminal() {
    for status in [JobStatus::Queued, JobStatus::Running] {
        assert!(!status.is_terminal(), "{status:?}");
    }
    for status in [
        JobStatus::Succeeded,
        JobStatus::Failed,
        JobStatus::Cancelled,
        JobStatus::Abandoned,
        JobStatus::Interrupted,
    ] {
        assert!(status.is_terminal(), "{status:?}");
    }
}

#[test]
fn an_observed_page_names_the_status_of_its_job() {
    assert_eq!(
        JobStatus::of_page(&json!({"job":{"status":"interrupted"}})),
        Some(JobStatus::Interrupted)
    );
    assert_eq!(JobStatus::of_page(&json!({"job":{}})), None);
    assert_eq!(JobStatus::of_page(&json!({})), None);
}

#[test]
fn a_job_id_is_its_session_and_sequence() {
    let id = JobId::new(SESSION, 12);
    assert_eq!(id.as_str(), format!("{SESSION}:12"));
    assert_eq!(id.to_string(), format!("{SESSION}:12"));
    assert_eq!(JobId::from_text("fixture").as_str(), "fixture");
}

#[test]
fn a_written_job_reads_back_and_is_interrupted_once_its_session_ends() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    assert!(store.serves(project.path()));
    assert!(!store.serves(&project.path().join("other")));
    let running = job(&session, 1, JobStatus::Running);
    store.write(&running).unwrap();
    let id = running.job_id.as_str();
    assert_eq!(JobStore::read(project.path(), id).unwrap().status, JobStatus::Running);

    let finished = job(&session, 2, JobStatus::Succeeded);
    store.write(&finished).unwrap();
    drop(store);
    assert_eq!(
        JobStore::read(project.path(), id).unwrap().status,
        JobStatus::Interrupted
    );
    assert_eq!(
        JobStore::read(project.path(), finished.job_id.as_str()).unwrap().status,
        JobStatus::Succeeded
    );
}

#[test]
fn a_second_store_cannot_hold_a_live_session() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let _first = JobStore::open(project.path(), &session).unwrap();
    assert!(JobStore::open(project.path(), &session).is_err());
}

#[test]
fn a_worker_writes_the_records_of_a_session_it_does_not_hold() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    let running = job(&session, 1, JobStatus::Running);
    let id = running.job_id.as_str();
    store.write(&running).unwrap();
    store.write_artifact(id, 1, "the session's").unwrap();

    let worker = JobStore::of_worker(project.path());
    assert_eq!(worker.add_artifact(id, "first").unwrap(), format!("{id}:2"));
    assert_eq!(worker.add_artifact(id, "second").unwrap(), format!("{id}:3"));
    let whole = page(project.path(), json!({"artifact":format!("{id}:1")})).unwrap();
    assert_eq!(whole["text"], "the session's");
    worker.write(&job(&session, 1, JobStatus::Succeeded)).unwrap();
    drop(worker);
    assert_eq!(JobStore::read(project.path(), id).unwrap().status, JobStatus::Succeeded);

    let next = job(&session, 2, JobStatus::Running);
    JobStore::of_worker(project.path()).write(&next).unwrap();
    let next = next.job_id.as_str();
    assert_eq!(JobStore::read(project.path(), next).unwrap().status, JobStatus::Running);
    drop(store);
    assert_eq!(
        JobStore::read(project.path(), next).unwrap().status,
        JobStatus::Interrupted
    );
    assert!(
        JobStore::of_worker(project.path())
            .add_artifact("nothing", "x")
            .is_err()
    );
}

#[test]
fn a_result_is_read_whole_wherever_it_is_kept() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    let mut job = job(&session, 1, JobStatus::Running);
    let id = job.job_id.clone();
    let result = || JobStore::result(project.path(), id.as_str());
    assert_eq!(result(), None);
    job.result = None;
    store.write(&job).unwrap();
    assert_eq!(result(), None);

    let whole = json!({"value":"a long text"});
    let artifact = store.add_artifact(id.as_str(), &whole.to_string()).unwrap();
    for (kept, expected) in [
        (whole.clone(), Some(whole.clone())),
        (json!({"artifact":artifact}), Some(json!({"artifact":artifact}))),
        (json!({"truncated":true,"artifact":artifact}), Some(whole)),
        (json!({"truncated":true,"artifact":format!("{id}:9")}), None),
    ] {
        job.result = Some(kept);
        store.write(&job).unwrap();
        assert_eq!(result(), expected);
    }
}

#[test]
fn a_job_id_cannot_name_a_path_outside_the_store() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("7.json"), "{}").unwrap();
    for id in ["../../../../7.json", "../../../..:7", "not-a-session:7", "7", ""] {
        assert!(JobStore::read(project.path(), id).is_none(), "{id}");
    }
    let store = JobStore::open(project.path(), &new_session_id()).unwrap();
    assert!(store.write(&job("../..", 7, JobStatus::Running)).is_err());
    assert!(store.write_artifact("not-a-session:7", 0, "text").is_err());
    store.remove("../../../..:7");
    assert!(project.path().join("7.json").exists());
}

#[test]
fn removing_a_job_removes_its_record_and_artifacts_only() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    for sequence in [1, 12] {
        let finished = job(&session, sequence, JobStatus::Succeeded);
        store.write(&finished).unwrap();
        store.write_artifact(finished.job_id.as_str(), 0, "text").unwrap();
        store.write_artifact(finished.job_id.as_str(), 1, "more").unwrap();
    }
    store.remove(&format!("{session}:1"));
    assert!(JobStore::read(project.path(), &format!("{session}:1")).is_none());
    assert!(JobStore::read(project.path(), &format!("{session}:12")).is_some());
    assert!(page(project.path(), json!({"artifact":format!("{session}:1:0")})).is_err());
    assert!(page(project.path(), json!({"artifact":format!("{session}:12:1")})).is_ok());
}

/// The sessions of a project, oldest first, that ended each of `ages` ago.
fn ended_sessions(project: &Path, ages: impl Iterator<Item = Duration>) -> Vec<String> {
    let ended = ages
        .map(|age| {
            let session = new_session_id();
            drop(JobStore::open(project, &session).unwrap());
            (session, SystemTime::now() - age)
        })
        .collect::<Vec<_>>();
    for (session, modified) in &ended {
        let folder = project.join(".acacia/editor/jobs").join(session);
        fs::set_times(folder, FileTimes::new().set_modified(*modified)).unwrap();
    }
    ended.into_iter().map(|(session, _)| session).collect()
}

fn kept(project: &Path, session: &str) -> bool {
    project.join(".acacia/editor/jobs").join(session).exists()
}

#[test]
fn a_session_older_than_a_day_is_forgotten_past_the_sixteen_newest() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    let day = Duration::from_secs(24 * 60 * 60);
    let ended = ended_sessions(
        project,
        (1..=20).rev().map(|minutes| day + Duration::from_secs(60 * minutes)),
    );
    let live = new_session_id();
    let _store = JobStore::open(project, &live).unwrap();
    let (forgotten, newest) = ended.split_at(4);
    assert!(forgotten.iter().all(|session| !kept(project, session)));
    assert!(newest.iter().all(|session| kept(project, session)));
    assert!(kept(project, &live));
}

#[test]
fn a_session_of_the_last_day_is_kept_however_many_are_newer() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    let day = Duration::from_secs(24 * 60 * 60);
    let ages = [day + Duration::from_secs(60), day - Duration::from_secs(60)]
        .into_iter()
        .chain((0..20).map(|_| Duration::from_secs(60)));
    let ended = ended_sessions(project, ages);
    let _store = JobStore::open(project, &new_session_id()).unwrap();
    assert!(!kept(project, &ended[0]), "past the newest and older than a day");
    assert!(ended[1..].iter().all(|session| kept(project, session)));
}

#[test]
fn a_result_is_kept_whole_and_read_back_in_pages() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    let artifact = store.write_artifact(&format!("{session}:4"), 2, "abcdéfg").unwrap();
    assert_eq!(artifact, format!("{session}:4:2"));

    let first = page(project.path(), json!({"artifact":artifact,"maxBytes":4})).unwrap();
    assert_eq!(first, json!({"text":"abcd","offset":0,"nextOffset":4,"totalBytes":8}));
    let second = page(project.path(), json!({"artifact":artifact,"offset":4,"maxBytes":1})).unwrap();
    assert_eq!(second, json!({"text":"é","offset":4,"nextOffset":6,"totalBytes":8}));
    let last = page(project.path(), json!({"artifact":artifact,"offset":6})).unwrap();
    assert_eq!(last, json!({"text":"fg","offset":6,"nextOffset":null,"totalBytes":8}));
}

#[test]
fn a_page_refuses_what_it_cannot_serve() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    let artifact = store.write_artifact(&format!("{session}:1"), 0, "é").unwrap();

    assert_eq!(
        page(project.path(), json!({"artifact":artifact,"offset":1})),
        Err("invalid_arguments".into())
    );
    assert_eq!(
        page(project.path(), json!({"artifact":artifact,"maxBytes":0})),
        Err("invalid_arguments".into())
    );
    assert_eq!(
        page(project.path(), json!({"artifact":artifact,"maxBytes":1024 * 1024 + 1})),
        Err("invalid_arguments".into())
    );
    assert!(page(project.path(), json!({"artifact":artifact,"maxBytes":1024 * 1024})).is_ok());
    assert_eq!(
        page(project.path(), json!({"artifact":artifact,"extra":1})),
        Err("invalid_arguments".into())
    );
    assert_eq!(
        page(project.path(), json!({"artifact":"nothing:0:0"})),
        Err("missing_artifact".into())
    );
    assert_eq!(
        JobStore::read_artifact(None, json!({"artifact":artifact})).map_err(|error| error.code.to_string()),
        Err("missing_artifact".into())
    );
}

#[test]
fn a_result_over_the_limit_is_not_kept() {
    let project = tempfile::tempdir().unwrap();
    let session = new_session_id();
    let store = JobStore::open(project.path(), &session).unwrap();
    let id = format!("{session}:1");
    let limit = 64 * 1024 * 1024;
    assert!(store.write_artifact(&id, 0, &"a".repeat(limit)).is_ok());
    assert!(store.write_artifact(&id, 1, &"a".repeat(limit + 1)).is_err());
}

#[test]
fn a_run_is_called_after_its_first_operation() {
    assert_eq!(run_label(["Game.Paint"].into_iter()), "Game.Paint");
    assert_eq!(
        run_label(["Game.Paint", "Game.Fill"].into_iter()),
        "Game.Paint and 1 more"
    );
    assert_eq!(
        run_label(["Game.Paint", "Game.Fill", "Game.Paint"].into_iter()),
        "Game.Paint and 2 more"
    );
    assert_eq!(run_label([].into_iter()), "");
}

#[test]
fn an_answer_that_belongs_to_no_run_is_a_job_that_is_over() {
    let job = Job::already_over("Game.Paint", json!([1]));
    assert_eq!((job.job_id.as_str(), job.label.as_str()), ("Game.Paint", "Game.Paint"));
    assert_eq!((job.status, job.progress_percent), (JobStatus::Succeeded, 100));
    assert_eq!(job.message, "Completed Game.Paint.");
    assert_eq!(job.result, Some(json!({"value":[1]})));
    assert_eq!(
        (job.started_at_ms, job.duration_ms),
        (Some(job.queued_at_ms), Some(0.0))
    );
    assert!(!job.cancellation_requested);
}
