//! Project routes an open editor has an `acacia` worker do.

use super::*;
use crate::cli_support::tools_that_never_end;
use acacia_editor_protocol::jobs::{Job, JobStatus, JobStore};
use acacia_process_supervisor::process_is_running;
use std::{
    process::{Child, ChildStderr},
    time::Instant,
};

const BUILD: &str = "Acacia.Project.Build";
const CHECK: &str = "Acacia.Project.Check";

fn start(project: &Path, command: &mut Command) -> String {
    let arguments = start_arguments(project, None);
    let output = run_command(command, &["run", api::LAUNCHER_EDITOR_START, "--args", &arguments]);
    assert!(output.status.success(), "{output:?}");
    let started: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(open_editor(project).unwrap()["endpoint"]["session"], started["session"]);
    started["socket"].as_str().unwrap().into()
}

/// A run of one call in the open editor, whose job the command has told of and
/// goes on to follow to its end.
struct Submitted {
    id: String,
    command: Child,
    _told: BufReader<ChildStderr>,
}

fn submit(project: &Path, api: &str, arguments: &Value) -> Submitted {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"))
        .current_dir(project)
        .args(["run", api, "--args", &arguments.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut told = BufReader::new(command.stderr.take().unwrap());
    let mut line = String::new();
    let id = loop {
        line.clear();
        assert!(told.read_line(&mut line).unwrap() > 0, "the run told of no job");
        if let Some(id) = line.trim().strip_prefix("The open editor runs this as job ") {
            break id.to_owned();
        }
    };
    Submitted {
        id,
        command,
        _told: told,
    }
}

impl Submitted {
    /// The record of the job once the command that follows it has ended.
    fn end(&mut self, project: &Path) -> Job {
        self.command.wait().unwrap();
        ended(project, &self.id)
    }
}

impl Drop for Submitted {
    fn drop(&mut self) {
        let _ = self.command.kill();
        let _ = self.command.wait();
    }
}

/// The record of a job, once it says that the job is over.
fn ended(project: &Path, id: &str) -> Job {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        let job = JobStore::read(project, id).unwrap();
        if job.status.is_terminal() {
            return job;
        }
        assert!(Instant::now() < deadline, "{job:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn message(job: &Job) -> &str {
    job.result.as_ref().unwrap()["error"]["message"].as_str().unwrap()
}

#[test]
fn a_worker_does_a_project_route_and_writes_the_record_of_the_editor_s_job() {
    crate::support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let socket = start(project, Command::new(env!("CARGO_BIN_EXE_acacia")).current_dir(project));
    let _session = Session { project, socket };

    let check = submit(project, CHECK, &json!({})).end(project);
    assert_eq!(check.status, JobStatus::Succeeded, "{check:?}");
    assert_eq!(check.result.unwrap()["value"]["errors"], json!([]));

    let build = submit(project, BUILD, &json!({"host":"missing"})).end(project);
    assert_eq!(build.status, JobStatus::Failed, "{build:?}");
    assert!(message(&build).contains("missing"), "{build:?}");
    let report = &build.result.as_ref().unwrap()["value"];
    assert_eq!(report["result"], "Failed", "{build:?}");
    assert_eq!(report["errors"], json!([message(&build)]), "{build:?}");
}

#[test]
fn one_build_runs_at_a_time_and_cancelling_it_stops_its_tools() {
    crate::support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    acacia_project::cargo_workspace::write_default(project, &[]).unwrap();
    let tools = tempfile::tempdir().unwrap();
    let socket = start(
        project,
        Command::new(env!("CARGO_BIN_EXE_acacia"))
            .current_dir(project)
            .env("PATH", tools_that_never_end(tools.path()))
            .env_remove("CARGO")
            .env_remove("RUSTC"),
    );
    let _session = Session { project, socket };

    let mut first = submit(project, BUILD, &json!({}));
    let started = tools.path().join("started");
    let deadline = Instant::now() + Duration::from_secs(45);
    while !started.exists() {
        let job = JobStore::read(project, &first.id).unwrap();
        assert!(!job.status.is_terminal() && Instant::now() < deadline, "{job:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let tool: u32 = fs::read_to_string(&started).unwrap().trim().parse().unwrap();

    let second = submit(project, BUILD, &json!({})).end(project);
    assert_eq!(second.status, JobStatus::Failed, "{second:?}");
    assert_eq!(message(&second), "A build is already running.");
    assert_eq!(JobStore::read(project, &first.id).unwrap().status, JobStatus::Running);

    success(
        project,
        &[
            "run",
            api::EDITOR_SESSION_JOBS_CANCEL,
            "--args",
            &json!({ "jobId": first.id }).to_string(),
        ],
    );
    let first = first.end(project);
    assert_eq!(first.status, JobStatus::Cancelled, "{first:?}");
    let deadline = Instant::now() + Duration::from_secs(30);
    while process_is_running(tool).unwrap() {
        assert!(Instant::now() < deadline, "the build's tool outlived it");
        std::thread::sleep(Duration::from_millis(20));
    }

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let check = submit(project, CHECK, &json!({})).end(project);
        if check.status == JobStatus::Succeeded {
            break;
        }
        assert_eq!(message(&check), "A build is already running.");
        assert!(Instant::now() < deadline, "the cancelled build kept the lease");
    }
}
