//! Where calls run: here, in the open editor, or nowhere.

use super::*;
use crate::cli_support::{JOB_RECORDS, interrupted, tools_that_never_end};
use acacia_editor_protocol::{
    jobs::{Job, JobId, JobStatus, JobStore, new_session_id},
    routes::api,
};

pub(super) fn command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
    command.current_dir(directory);
    command
}

fn start<'a>(project: &'a Path, command: &mut Command) -> Session<'a> {
    let arguments = start_arguments(project, None);
    let output = run_command(command, &["run", api::LAUNCHER_EDITOR_START, "--args", &arguments]);
    assert!(output.status.success(), "{output:?}");
    let started: Value = serde_json::from_slice(&output.stdout).unwrap();
    Session {
        project,
        socket: started["socket"].as_str().unwrap().into(),
    }
}

pub(super) fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

/// How many sessions left job records in `project`: one for its editor, and one
/// for each command that ran a route itself.
pub(super) fn recording_sessions(project: &Path) -> usize {
    fs::read_dir(project.join(JOB_RECORDS)).map_or(0, Iterator::count)
}

/// The job a command left to the open editor, as the editor recorded it.
pub(super) fn job_in_editor(project: &Path, output: &Output) -> Job {
    let told = text(&output.stderr);
    let id = told
        .lines()
        .find_map(|line| line.strip_prefix("The open editor runs this as job "))
        .unwrap_or_else(|| panic!("{told}"));
    JobStore::read(project, id).unwrap()
}

#[test]
fn a_verb_runs_in_the_open_editor_as_it_runs_without_one() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    fs::write(project.join("assets/broken.acacia"), "invalid node").unwrap();
    let typed = ["check", "assets/broken.acacia", "--json"];
    let report = |output: &Output| {
        let mut report: Value = serde_json::from_slice(&output.stdout).unwrap();
        report["duration_ms"].take();
        report
    };

    let here = run(project, &typed);
    assert_eq!(recording_sessions(project), 1);
    let session = start(project, &mut command(project));
    let sessions = recording_sessions(project);
    let there = run(project, &typed);
    let job = job_in_editor(project, &there);
    assert_eq!(
        recording_sessions(project),
        sessions + 1,
        "more than the editor left a record"
    );
    assert_eq!(job.status, JobStatus::Failed, "{job:?}");
    assert_eq!(job.label, api::PROJECT_CHECK);
    assert_eq!(there.status.code(), here.status.code());
    assert_eq!(report(&there), report(&here));
    assert_eq!(report(&here)["checked"], 1);
    let failure = |output: &Output| text(&output.stderr).split_once("error: ").unwrap().1.to_owned();
    assert_eq!(failure(&there), failure(&here));

    drop(session);
    let again = run(project, &typed);
    assert_eq!(report(&again), report(&here));
    assert_eq!(recording_sessions(project), sessions + 2);
}

#[test]
fn ctrl_c_cancels_the_job_in_the_open_editor() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let tools = tempfile::tempdir().unwrap();
    let path = tools_that_never_end(tools.path());
    let _session = start(project, command(project).env("PATH", path).env_remove("CARGO"));

    let stderr = project.join("stderr");
    let status = interrupted(
        command(project)
            .arg("doctor")
            .stderr(fs::File::create(&stderr).unwrap()),
        1,
        &|| tools.path().join("started").exists(),
    );
    assert_eq!(status.code(), Some(130), "{status}");
    let output = Output {
        status,
        stdout: Vec::new(),
        stderr: fs::read(&stderr).unwrap(),
    };
    let job = job_in_editor(project, &output);
    assert_eq!(job.status, JobStatus::Cancelled, "{job:?}");
    assert!(job.cancellation_requested);
}

#[test]
fn a_worker_never_hands_its_work_back_to_the_editor() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    project_fixture(project);
    let window = Window::open(project, |_| Value::Null);
    let session = new_session_id();
    let store = JobStore::open(project, &session).unwrap();
    let given = |sequence| {
        let job = Job {
            job_id: JobId::new(&session, sequence),
            label: api::PROJECT_CHECK.into(),
            status: JobStatus::Running,
            progress_percent: 0,
            message: String::new(),
            cancellation_requested: false,
            result: None,
            queued_at_ms: 0,
            started_at_ms: None,
            duration_ms: None,
        };
        store.write(&job).unwrap();
        job.job_id
    };
    let ended = |job: &JobId| JobStore::read(project, job.as_str()).unwrap().status;

    let job = given(1);
    let mut worker = command(project)
        .args(["--worker-job", job.as_str(), "internal", "route", api::PROJECT_CHECK])
        .args(["--project", "."])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = worker.stdin.take().unwrap();
    writeln!(input, "{{}}").unwrap();
    assert!(worker.wait().unwrap().success());
    drop(input);
    assert_eq!(ended(&job), JobStatus::Succeeded);

    let job = given(2);
    let checked = run(project, &["--worker-job", job.as_str(), "check"]);
    assert!(checked.status.success(), "{checked:?}");
    assert_eq!(ended(&job), JobStatus::Succeeded);
    assert_eq!(window.received(), [] as [Value; 0]);
}

#[test]
fn an_editor_is_sent_paths_that_mean_the_same_to_it() {
    let temp = tempfile::tempdir().unwrap();
    let elsewhere = temp.path().canonicalize().unwrap();
    let project = elsewhere.join("game");
    fs::create_dir(&project).unwrap();
    project_fixture(&project);
    fs::write(project.join("assets/one.acacia"), "").unwrap();
    let window = Window::open(&project, |run| match run["operation"].as_str().unwrap() {
        "Acacia.Project.Check" => json!({ "checked": 1, "errors": [], "duration_ms": 0.0 }),
        _ => json!({ "added": "tool", "packages": [] }),
    });
    let sent = |directory: &Path, arguments: &[&str]| -> Value {
        let output = run(directory, arguments);
        assert!(output.status.success(), "{output:?}");
        window.received().pop().unwrap()["args"].take()
    };

    let file = sent(&elsewhere, &["check", "game/assets/one.acacia"]);
    assert_eq!(file["path"], json!(project.join("assets/one.acacia")));
    assert_eq!(file["pathLabel"], "game/assets/one.acacia");
    let labelled = sent(&project, &["check", "assets/one.acacia", "--path-label", "staged"]);
    assert_eq!(labelled["path"], "assets/one.acacia");
    assert_eq!(labelled["pathLabel"], "staged");

    let add = ["pkg", "add", "tool", "--path", "--project"];
    let from_elsewhere = sent(&elsewhere, &[&add[..], &["game"]].concat());
    assert_eq!(from_elsewhere["nameOrUrl"], json!(elsewhere.join("tool")));
    let from_the_project = sent(&project, &[&add[..], &["."]].concat());
    assert_eq!(from_the_project["nameOrUrl"], "tool");
}
