//! Project routes an open editor has an `acacia` worker do.

use super::*;
use acacia_editor_protocol::jobs::{Job, JobStatus, JobStore};
use acacia_process_supervisor::process_is_running;
use std::{os::unix::fs::PermissionsExt, time::Instant};

const BUILD: &str = "Acacia.Project.Build";
const CHECK: &str = "Acacia.Project.Check";

fn start(project: &Path, command: &mut Command) -> String {
    let output = run_command(command, &["editor", "headless", "run", "session.start"]);
    assert!(output.status.success(), "{output:?}");
    let started: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(open_editor(project).unwrap()["endpoint"]["session"], started["session"]);
    started["socket"].as_str().unwrap().into()
}

/// Submit a run of one call to the open editor and answer its id.
fn submit(project: &Path, api: &str, arguments: &Value) -> String {
    let submitted = success(
        project,
        &[
            "editor",
            "headless",
            "run",
            api,
            "--args",
            &arguments.to_string(),
            "--detach",
        ],
    );
    submitted["jobId"].as_str().unwrap().into()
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

    let check = ended(project, &submit(project, CHECK, &json!({})));
    assert_eq!(check.status, JobStatus::Succeeded, "{check:?}");
    assert_eq!(check.result.unwrap()["value"]["errors"], json!([]));

    let build = ended(project, &submit(project, BUILD, &json!({"host":"missing"})));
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
    for tool in ["cargo", "rustc"] {
        let tool = tools.path().join(tool);
        fs::write(
            &tool,
            "#!/bin/sh\necho $$ > \"${0%/*}/part\"\nmv \"${0%/*}/part\" \"${0%/*}/started\"\nexec /bin/sleep 600\n",
        )
        .unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let inherited = std::env::var_os("PATH").unwrap();
    let path =
        std::env::join_paths(std::iter::once(tools.path().to_path_buf()).chain(std::env::split_paths(&inherited)))
            .unwrap();
    let socket = start(
        project,
        Command::new(env!("CARGO_BIN_EXE_acacia"))
            .current_dir(project)
            .env("PATH", path)
            .env_remove("CARGO")
            .env_remove("RUSTC"),
    );
    let _session = Session { project, socket };

    let first = submit(project, BUILD, &json!({}));
    let started = tools.path().join("started");
    let deadline = Instant::now() + Duration::from_secs(45);
    while !started.exists() {
        let job = JobStore::read(project, &first).unwrap();
        assert!(!job.status.is_terminal() && Instant::now() < deadline, "{job:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let tool: u32 = fs::read_to_string(&started).unwrap().trim().parse().unwrap();

    let second = ended(project, &submit(project, BUILD, &json!({})));
    assert_eq!(second.status, JobStatus::Failed, "{second:?}");
    assert_eq!(message(&second), "A build is already running.");
    assert_eq!(JobStore::read(project, &first).unwrap().status, JobStatus::Running);

    success(
        project,
        &[
            "editor",
            "headless",
            "run",
            "Acacia.Editor.Session.Jobs.Cancel",
            "--args",
            &json!({ "jobId": first }).to_string(),
        ],
    );
    let first = ended(project, &first);
    assert_eq!(first.status, JobStatus::Cancelled, "{first:?}");
    let deadline = Instant::now() + Duration::from_secs(30);
    while process_is_running(tool).unwrap() {
        assert!(Instant::now() < deadline, "the build's tool outlived it");
        std::thread::sleep(Duration::from_millis(20));
    }

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let check = ended(project, &submit(project, CHECK, &json!({})));
        if check.status == JobStatus::Succeeded {
            break;
        }
        assert_eq!(message(&check), "A build is already running.");
        assert!(Instant::now() < deadline, "the cancelled build kept the lease");
    }
}
