//! The jobs `acacia mcp` runs itself, on a project no editor has open.

use std::{ffi::CString, fs, os::unix::ffi::OsStrExt, path::Path, time::Duration};

use acacia_editor_protocol::{
    jobs::{JobStatus, JobStore},
    routes::api,
};
use acacia_process_supervisor::process_is_running;
use serde_json::{Value, json};

use super::support::{DEADLINE, McpProcess, StdioClient, ended, status, tool_outcome};
use crate::cli_support::tools_that_never_end;

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    let manifest = "[project]\nname = 'hosted'\n[engine.packages]\nenabled = []\n";
    fs::write(project.path().join("acacia.toml"), manifest).unwrap();
    fs::create_dir(project.path().join("assets")).unwrap();
    project
}

/// An agent on `project`, whose server finds the programs it runs on `path`.
async fn agent_with(project: &Path, path: std::ffi::OsString) -> StdioClient {
    let mut server = McpProcess::command();
    server
        .arg("--project")
        .arg(project)
        .env("PATH", path)
        .env_remove("CARGO")
        .env_remove("RUSTC");
    let child = server.spawn().unwrap();
    StdioClient::over(McpProcess { child }).await
}

/// Run `operation`, and answer the id of the job it is.
async fn started(agent: &mut StdioClient, operation: &str, args: Value) -> Value {
    let run = json!({"operation":operation,"args":args});
    let mut job = tool_outcome(agent, "run", run).await.unwrap();
    assert_eq!(status(&job), JobStatus::Running, "{job}");
    assert_eq!(job["label"], operation);
    job["jobId"].take()
}

fn recorded(project: &Path, id: &Value) -> JobStatus {
    JobStore::read(project, id.as_str().unwrap())
        .expect("the job's record")
        .status
}

async fn eventually<T>(what: &str, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + DEADLINE;
    loop {
        if let Some(found) = probe() {
            return found;
        }
        assert!(tokio::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The process id of the program a job on `tools` waits for.
async fn waiting_tool(tools: &Path) -> u32 {
    let started = eventually("no tool started", || fs::read_to_string(tools.join("started")).ok()).await;
    started.trim().parse().unwrap()
}

#[cfg(feature = "build")]
#[tokio::test]
async fn a_build_is_answered_at_once_and_followed_to_its_end() {
    use std::os::unix::fs::PermissionsExt;

    crate::support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
    let project = project();
    let root = project.path();
    acacia_project::cargo_workspace::write_default(root, &[]).unwrap();
    let tools = tempfile::tempdir().unwrap();
    for tool in ["cargo", "rustc"] {
        let tool = tools.path().join(tool);
        let script = "#!/bin/sh\necho 'a tool prints'\n: > \"${0%/*}/started\"\n\
                      while [ ! -e \"${0%/*}/finish\" ]; do /bin/sleep 0.05; done\nexit 1\n";
        fs::write(&tool, script).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let inherited = std::env::var_os("PATH").unwrap();
    let path = std::iter::once(tools.path().to_path_buf()).chain(std::env::split_paths(&inherited));
    let mut agent = agent_with(root, std::env::join_paths(path).unwrap()).await;

    let build = started(&mut agent, api::PROJECT_BUILD, json!({})).await;
    eventually("the build started no tool", || {
        tools.path().join("started").exists().then_some(())
    })
    .await;
    let page = tool_outcome(&mut agent, "observe", json!({"jobId":build}))
        .await
        .unwrap();
    assert_eq!(status(&page["job"]), JobStatus::Running);
    assert_eq!(recorded(root, &build), JobStatus::Running);
    let beside = started(&mut agent, api::PROJECT_ENGINE_PACKAGES_LIST, json!({})).await;
    assert_eq!(status(&ended(&mut agent, &beside).await), JobStatus::Succeeded);
    let page = tool_outcome(&mut agent, "observe", json!({"jobId":build}))
        .await
        .unwrap();
    assert_eq!(status(&page["job"]), JobStatus::Running);

    fs::write(tools.path().join("finish"), "").unwrap();
    let job = ended(&mut agent, &build).await;
    assert_eq!(status(&job), JobStatus::Failed, "{job}");
    assert_eq!(job["result"]["value"]["result"], "Failed", "{job}");
    assert_eq!(recorded(root, &build), JobStatus::Failed);
    agent.shutdown().await;
}

#[tokio::test]
async fn a_job_is_cancelled_with_the_tool_it_waits_for() {
    let project = project();
    let tools = tempfile::tempdir().unwrap();
    let mut agent = agent_with(project.path(), tools_that_never_end(tools.path())).await;
    let doctor = started(&mut agent, api::PROJECT_DOCTOR, json!({})).await;
    let tool = waiting_tool(tools.path()).await;
    let cancel = json!({"operation":api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":doctor}});
    let asked = tool_outcome(&mut agent, "run", cancel).await.unwrap();
    assert_eq!(asked["jobId"], doctor);
    assert_eq!(asked["cancellationRequested"], true);
    let job = ended(&mut agent, &doctor).await;
    assert_eq!(status(&job), JobStatus::Cancelled, "{job}");
    assert_eq!(recorded(project.path(), &doctor), JobStatus::Cancelled);
    assert!(!process_is_running(tool).unwrap(), "the tool outlived its job");
    agent.shutdown().await;
}

#[tokio::test]
async fn a_server_that_ends_stops_its_jobs_and_leaves_them_interrupted() {
    for signal in [None, Some(libc::SIGINT), Some(libc::SIGTERM)] {
        let project = project();
        let tools = tempfile::tempdir().unwrap();
        let mut agent = agent_with(project.path(), tools_that_never_end(tools.path())).await;
        let doctor = started(&mut agent, api::PROJECT_DOCTOR, json!({})).await;
        let tool = waiting_tool(tools.path()).await;
        match signal {
            None => agent.shutdown().await,
            Some(signal) => assert_eq!(agent.signal(signal).await.code(), Some(130), "{signal}"),
        }
        assert!(
            !process_is_running(tool).unwrap(),
            "{signal:?}: the tool outlived the server"
        );
        assert_eq!(recorded(project.path(), &doctor), JobStatus::Interrupted, "{signal:?}");
    }
}

#[tokio::test]
async fn a_killed_server_leaves_its_job_interrupted_for_the_next_one() {
    let project = project();
    let root = project.path();
    // Opening a pipe nobody writes to never returns.
    let pipe = CString::new(root.join("pipe.acacia").as_os_str().as_bytes()).unwrap();
    // SAFETY: `pipe` is a NUL-terminated path that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let mut agent = StdioClient::over(McpProcess::on_project(root)).await;
    let check = started(&mut agent, api::PROJECT_CHECK, json!({"path":"pipe.acacia"})).await;
    assert_eq!(recorded(root, &check), JobStatus::Running);
    assert_eq!(agent.signal(libc::SIGKILL).await.code(), None);
    assert_eq!(recorded(root, &check), JobStatus::Interrupted);

    let mut agent = StdioClient::over(McpProcess::on_project(root)).await;
    let job = ended(&mut agent, &check).await;
    assert_eq!(status(&job), JobStatus::Interrupted, "{job}");
    assert_eq!(job["label"], api::PROJECT_CHECK);
    agent.shutdown().await;
}
