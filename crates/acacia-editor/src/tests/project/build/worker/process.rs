//! The worker's life, with a shell script standing in for `acacia`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use acacia_editor_protocol::agentic::DEFAULT_RUN_MAX_BYTES;
use acacia_editor_protocol::jobs::{Job, JobStatus, new_session_id};
use acacia_process_supervisor::{process_is_running, write_executable};
use serde_json::json;

use super::super::*;

/// A project an editor holds, with one job running in it.
struct Editor {
    project: tempfile::TempDir,
    store: JobStore,
    job: Job,
}

impl Editor {
    fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        let session = new_session_id();
        let store = JobStore::open(project.path(), &session).unwrap();
        let job = Job {
            job_id: JobId::new(&session, 1),
            label: "a run".into(),
            status: JobStatus::Running,
            progress_percent: 0,
            message: String::new(),
            cancellation_requested: false,
            result: None,
            queued_at_ms: 1,
            started_at_ms: Some(1),
            duration_ms: None,
        };
        store.write(&job).unwrap();
        Self { project, store, job }
    }

    /// A worker whose `acacia` is `script`.
    fn worker(&self, script: &str) -> RouteWorker {
        let acacia_bin = self.project.path().join("acacia");
        write_executable(&acacia_bin, format!("#!/bin/sh\n{script}\n").as_bytes()).unwrap();
        RouteWorker {
            project_dir: self.project.path().to_owned(),
            acacia_bin,
            api: "Acacia.Project.Check",
            arguments: json!({"source":"assets"}),
        }
    }

    /// Leave `result` in the job's record, as a worker does at its end.
    fn end(&self, status: JobStatus, result: Value) {
        self.store
            .write(&Job {
                status,
                result: Some(result),
                ..self.job.clone()
            })
            .unwrap();
    }

    fn run(&self, script: &str) -> (Result<Value, RouteWorkerError>, Vec<String>) {
        let mut lines = Vec::new();
        let result = self
            .worker(script)
            .run(&self.job.job_id, &BuildCancelHandle::new(), |line| lines.push(line));
        (result, lines)
    }
}

/// Wait until `pid` is gone, as its new parent reaps it.
fn assert_ends(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_is_running(pid).unwrap() {
        assert!(Instant::now() < deadline, "process {pid} is still running");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_worker_is_told_its_job_route_and_arguments_and_streams_its_lines() {
    let editor = Editor::new();
    editor.end(JobStatus::Succeeded, json!({"value":{"checked":3}}));
    let (result, mut lines) = editor.run("echo \"$@\"\npwd -P\nread -r arguments\necho \"$arguments\" >&2\necho done");
    assert_eq!(result, Ok(json!({"checked":3})));
    // Lines keep their order within one stream, not between the two.
    let error_line = lines.iter().position(|line| line == r#"{"source":"assets"}"#);
    lines.remove(error_line.expect("the worker is given its arguments"));
    let folder = editor.project.path().canonicalize().unwrap();
    let project = editor.project.path().display();
    let job = &editor.job.job_id;
    assert_eq!(
        lines,
        [
            format!("--worker-job {job} internal route Acacia.Project.Check --project {project}"),
            folder.display().to_string(),
            "done".into(),
        ]
    );
}

#[test]
fn a_worker_ends_as_the_record_of_its_job_says() {
    let editor = Editor::new();
    let failed = |message: &str, value| {
        Err(RouteWorkerError::RouteFailed {
            message: message.into(),
            value,
        })
    };
    let long = "x".repeat(DEFAULT_RUN_MAX_BYTES);
    let artifact = editor
        .store
        .add_artifact(editor.job.job_id.as_str(), &json!({"value":long}).to_string())
        .unwrap();
    for (status, result, expected) in [
        (
            JobStatus::Failed,
            json!({"value":{"errors":1},"error":{"code":"failed","message":"1 file is broken"}}),
            failed("1 file is broken", Some(json!({"errors":1}))),
        ),
        (
            JobStatus::Failed,
            json!({"error":{"code":"failed","message":"no such target"}}),
            failed("no such target", None),
        ),
        (
            JobStatus::Cancelled,
            json!({"error":{"code":"cancelled","message":"Cancelled"}}),
            Err(RouteWorkerError::Cancelled),
        ),
        (JobStatus::Succeeded, json!({"value":null}), Ok(Value::Null)),
        (
            JobStatus::Succeeded,
            json!({"truncated":true,"artifact":artifact}),
            Ok(json!(long)),
        ),
    ] {
        editor.end(status, result);
        assert_eq!(editor.run("exit 1").0, expected);
    }
}

#[test]
fn a_worker_that_leaves_no_result_fails_with_its_last_error() {
    let editor = Editor::new();
    for (script, expected) in [
        (
            "echo 'error: first' >&2\necho 'error: the disk is full' >&2\nexit 3",
            "the disk is full",
        ),
        (
            "echo working\nexit 3",
            "The acacia CLI left no result (exit status: 3).",
        ),
    ] {
        assert_eq!(
            editor.run(script).0,
            Err(RouteWorkerError::RouteFailed {
                message: expected.into(),
                value: None
            })
        );
    }
}

#[test]
fn a_worker_that_cannot_start_says_so() {
    let editor = Editor::new();
    let mut worker = editor.worker("");
    worker.acacia_bin = editor.project.path().join("missing");
    let run = |cancel: &BuildCancelHandle| worker.run(&editor.job.job_id, cancel, |_| {});
    assert!(matches!(
        run(&BuildCancelHandle::new()),
        Err(RouteWorkerError::Spawn(_))
    ));
    let cancelled = BuildCancelHandle::with_flag(Arc::new(AtomicBool::new(true)));
    assert_eq!(run(&cancelled), Err(RouteWorkerError::Cancelled));
}

#[test]
fn a_cancelled_worker_stops_its_own_work_first() {
    let editor = Editor::new();
    let cancel = BuildCancelHandle::new();
    let mut lines = Vec::new();
    let result = editor
        .worker("read -r arguments\necho working\ncat >/dev/null\necho cleaned up")
        .run(&editor.job.job_id, &cancel, |line| {
            if line == "working" {
                cancel.cancel();
            }
            lines.push(line);
        });
    assert_eq!(result, Err(RouteWorkerError::Cancelled));
    assert_eq!(lines, ["working", "cleaned up"]);
}

#[test]
fn a_worker_that_does_not_stop_is_killed_with_what_it_started() {
    let editor = Editor::new();
    let worker = editor.worker("sleep 60 &\necho $!\nwait");
    let requested = Arc::new(AtomicBool::new(false));
    let cancel = BuildCancelHandle::with_flag(Arc::clone(&requested));
    let (pids, pid) = mpsc::channel();
    let job = editor.job.job_id.clone();
    let run = std::thread::spawn(move || {
        worker.run_with_grace(&job, &cancel, Duration::from_millis(50), |line| {
            pids.send(line.parse::<u32>().unwrap()).unwrap();
        })
    });
    let pid = pid.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(process_is_running(pid).unwrap());
    requested.store(true, Ordering::SeqCst);
    assert_eq!(run.join().unwrap(), Err(RouteWorkerError::Cancelled));
    assert_ends(pid);
}

#[test]
fn a_cancelled_worker_leaves_nothing_of_its_group_behind() {
    let editor = Editor::new();
    let cancel = BuildCancelHandle::new();
    let mut started = None;
    let result = editor
        .worker("sleep 60 &\necho $!\nexit 0")
        .run(&editor.job.job_id, &cancel, |line| {
            started = line.parse().ok();
            cancel.cancel();
        });
    assert_eq!(result, Err(RouteWorkerError::Cancelled));
    assert_ends(started.unwrap());
}

/// The adb daemon a device run starts holds the pipes of the worker that has
/// ended.
#[test]
fn a_process_that_outlives_its_worker_does_not_hold_the_end_back() {
    let editor = Editor::new();
    editor.end(JobStatus::Succeeded, json!({"value":null}));
    let started = Instant::now();
    let (result, lines) = editor.run("sleep 8 &\necho $!");
    assert_eq!(result, Ok(Value::Null));
    assert!(started.elapsed() < Duration::from_secs(6), "{:?}", started.elapsed());
    assert!(process_is_running(lines[0].parse().unwrap()).unwrap());
}
