use std::{ffi::CString, os::unix::ffi::OsStrExt, path::Path};

use acacia_editor_protocol::{
    agentic::{DEFAULT_RUN_MAX_BYTES, MAX_RUN_MAX_BYTES, RunArguments},
    jobs::{JobStatus, JobStore},
    routes::api,
};
use serde_json::json;

use super::*;

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), "[project]\nname = 'jobs'\n").unwrap();
    project
}

fn check(args: Value) -> HostedRun {
    let run = RunArguments {
        operation: Some(api::PROJECT_CHECK.into()),
        args: Some(args),
        ..Default::default()
    };
    HostedRun::of(&run, None).unwrap()
}

/// A node file in `folder` that keeps whoever checks it waiting.
fn pipe(folder: &Path) -> PathBuf {
    let path = folder.join("pipe.acacia");
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a NUL-terminated path that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    path
}

/// End the wait of every job of `jobs` that checks `pipe`.
fn release(jobs: &HostedJobs, pipe: &Path) {
    while !jobs.kept().running.is_empty() {
        drop(std::fs::File::options().read(true).write(true).open(pipe).unwrap());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Run `run` to its end, and answer its id.
fn ended(jobs: &Arc<HostedJobs>, run: HostedRun, max_bytes: usize) -> String {
    let job = jobs.start(run, max_bytes).unwrap();
    let kept = jobs
        .settled
        .wait_timeout_while(jobs.kept(), Duration::from_secs(30), |kept| !kept.running.is_empty());
    assert!(!kept.unwrap().1.timed_out());
    job.job_id.to_string()
}

fn look(jobs: &HostedJobs, id: &str) -> Result<Value, RouteError> {
    let args = ObserveArguments {
        job_id: Some(id.to_owned()),
        ..Default::default()
    };
    jobs.observe(&args).map(|mut page| page["job"].take())
}

#[test]
fn a_job_is_answered_while_it_runs_and_recorded_when_it_ends() {
    let project = project();
    let pipe = pipe(project.path());
    let jobs = Arc::new(HostedJobs::of(Some(project.path().to_owned())));
    let job = jobs.start(check(json!({"path":pipe})), DEFAULT_RUN_MAX_BYTES).unwrap();
    let id = job.job_id.as_str();
    assert_eq!(
        (job.status, job.label.as_str()),
        (JobStatus::Running, api::PROJECT_CHECK)
    );
    assert!(jobs.gave(id));
    assert_eq!(look(&jobs, id).unwrap(), json!(job));
    assert_eq!(JobStore::read(project.path(), id).unwrap(), job);

    release(&jobs, &pipe);
    let over = look(&jobs, id).unwrap();
    assert_eq!(over["status"], "failed", "{over}");
    assert_eq!(over["result"]["value"]["checked"], 1);
    let recorded = JobStore::read(project.path(), id).unwrap();
    assert_eq!(json!(recorded).to_string(), over.to_string());
}

#[test]
fn a_job_stops_when_it_is_cancelled() {
    let project = project();
    let pipe = pipe(project.path());
    let jobs = Arc::new(HostedJobs::of(None));
    let [first, second] = [(); 2].map(|()| {
        jobs.start(check(json!({"path":pipe})), DEFAULT_RUN_MAX_BYTES)
            .unwrap()
            .job_id
    });
    let asked = jobs.cancel(first.as_str()).unwrap();
    assert_eq!(asked["jobId"], first.as_str());
    assert_eq!(asked["cancellationRequested"], true);
    release(&jobs, &pipe);
    assert_eq!(look(&jobs, first.as_str()).unwrap()["status"], "cancelled");
    assert_eq!(look(&jobs, second.as_str()).unwrap()["status"], "failed");
    assert_eq!(jobs.cancel("nobody:1").unwrap_err().code, "missing_job");
}

#[test]
fn a_server_that_is_full_takes_no_more_jobs() {
    let project = project();
    let pipe = pipe(project.path());
    let jobs = Arc::new(HostedJobs::of(None));
    for _ in 0..MAX_PENDING {
        jobs.start(check(json!({"path":pipe})), DEFAULT_RUN_MAX_BYTES).unwrap();
    }
    let refused = jobs.start(check(json!({"source":""})), DEFAULT_RUN_MAX_BYTES);
    assert_eq!(refused.unwrap_err(), busy());
    release(&jobs, &pipe);
    ended(&jobs, check(json!({"source":""})), DEFAULT_RUN_MAX_BYTES);
}

#[test]
fn the_job_that_ended_first_is_forgotten_first() {
    let jobs = Arc::new(HostedJobs::of(None));
    let ids: Vec<_> = (0..=MAX_JOBS)
        .map(|_| ended(&jobs, check(json!({"source":""})), DEFAULT_RUN_MAX_BYTES))
        .collect();
    assert_eq!(look(&jobs, &ids[0]).unwrap_err().code, "missing_job");
    assert!(ids[1..].iter().all(|id| look(&jobs, id).is_ok()));
}

#[test]
fn the_results_of_the_jobs_take_no_more_memory_than_a_session_may() {
    let jobs = Arc::new(HostedJobs::of(None));
    let label = "x".repeat(MAX_RUN_MAX_BYTES / 2 - 1024);
    let large = || ended(&jobs, check(json!({"source":"","pathLabel":label})), MAX_RUN_MAX_BYTES);
    let first = large();
    let bytes = look(&jobs, &first).unwrap()["result"].to_string().len();
    assert!(bytes > label.len(), "{bytes}");
    let others: Vec<_> = (0..MAX_RETAINED_BYTES / bytes).map(|_| large()).collect();
    assert_eq!(look(&jobs, &first).unwrap_err().code, "missing_job");
    assert!(others.iter().all(|id| look(&jobs, id).is_ok()));
}

#[test]
fn the_end_of_the_server_stops_its_jobs_and_leaves_them_interrupted() {
    let project = project();
    let pipe = pipe(project.path());
    let jobs = Arc::new(HostedJobs::of(Some(project.path().to_owned())));
    let job = jobs.start(check(json!({"path":pipe})), DEFAULT_RUN_MAX_BYTES).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| jobs.close());
        while !jobs.kept().is_closed {
            std::thread::yield_now();
        }
        release(&jobs, &pipe);
    });
    assert_eq!(look(&jobs, job.job_id.as_str()).unwrap()["status"], "cancelled");
    let recorded = JobStore::read(project.path(), job.job_id.as_str()).unwrap();
    assert_eq!(recorded.status, JobStatus::Interrupted);
    let refused = jobs.start(check(json!({"source":""})), DEFAULT_RUN_MAX_BYTES);
    assert_eq!(refused.unwrap_err(), busy());
}
