use crate::error::EditorCliError as Error;
use acacia_editor_client::EditorClient;
use acacia_editor_protocol::{
    EditorHostResponse,
    agentic::SessionRegistration,
    editor_lock::{EditorLockError, EditorRecord, HostMode, editor_dir, ensure_closed, find_editor},
};
use std::{
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a session started for a detached run waits for more work. Nobody is
/// holding it open, and its results stay readable after it has stopped.
const DETACHED_IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// The time between two looks at an editor that is starting or stopping.
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

pub(super) fn ephemeral_socket() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!("acacia-{}-{nanos:x}-{sequence}.sock", std::process::id()))
}

pub(super) async fn start_session(
    project: &Path,
    socket: Option<PathBuf>,
    idle_timeout: Option<Duration>,
) -> Result<(), Error> {
    let project = project.canonicalize()?;
    ensure_closed(&project)?;
    super::output(spawn_session(&project, socket.unwrap_or_else(ephemeral_socket), idle_timeout).await?)
}

/// The socket of the editor that has `project` open, windowed or headless, or
/// `None` when no editor has. A headless one that is starting or stopping is
/// waited for; a windowed one without a socket may never get one, so it is an
/// error that names it.
pub(super) async fn socket_of_open_editor(project: &Path) -> Result<Option<PathBuf>, Error> {
    loop {
        let Some(editor) = find_editor(project)? else {
            return Ok(None);
        };
        match &editor.record {
            Some(EditorRecord {
                endpoint: Some(endpoint),
                ..
            }) => return Ok(Some(endpoint.socket.clone())),
            Some(EditorRecord {
                mode: HostMode::Live, ..
            }) => {
                let project = project.to_path_buf();
                return Err(EditorLockError::AlreadyOpen { project, editor }.into());
            }
            _ => tokio::time::sleep(LOOK_INTERVAL).await,
        }
    }
}

/// The socket of the editor detached work goes to: the one that has `project`
/// open, or a session started now, which stops itself when it runs out of work.
///
/// Detached runs started together share one session: the project's editor lock
/// lets one of the hosts they start through, and the others find that one.
pub(super) async fn session_for_detached_run(project: &Path, idle_timeout: Option<Duration>) -> Result<PathBuf, Error> {
    let project = project.canonicalize()?;
    let idle_timeout = idle_timeout.unwrap_or(DETACHED_IDLE_TIMEOUT);
    loop {
        if let Some(socket) = socket_of_open_editor(&project).await? {
            return Ok(socket);
        }
        let socket = ephemeral_socket();
        let started = match spawn_session(&project, socket.clone(), Some(idle_timeout)).await {
            Err(Error::HostExitedDuringStartup { .. }) if find_editor(&project)?.is_some() => continue,
            started => started?,
        };
        let started: SessionRegistration = serde_json::to_value(&started.value).and_then(serde_json::from_value)?;
        eprintln!(
            "Started headless session {}; it stops after {} seconds with nothing to do",
            started.session,
            idle_timeout.as_secs()
        );
        return Ok(socket);
    }
}

/// Wait until the editor process `pid` has let go of `project`, so that the next
/// command can open it.
pub(super) async fn wait_until_closed(project: &Path, pid: u32) -> Result<(), Error> {
    while find_editor(project)?.is_some_and(|editor| editor.record.is_none_or(|record| record.pid == pid)) {
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    Ok(())
}

fn staging_log_path(directory: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    directory.join(format!("host-starting-{}-{nanos:x}-{sequence}.log", std::process::id()))
}

fn host_log_path(directory: &Path, host_pid: u32) -> PathBuf {
    directory.join(format!("host-{host_pid}.log"))
}

fn rename_host_log(staging_log: PathBuf, directory: &Path, host_pid: u32) -> PathBuf {
    let target = host_log_path(directory, host_pid);
    match std::fs::rename(&staging_log, &target) {
        Ok(()) => target,
        Err(_) => staging_log,
    }
}

/// Start a session's own host process, and answer once the editor record of the
/// project names it, so that any later command can find it.
///
/// No deadline: a first start downloads the pinned .NET SDK for as long as the
/// network takes, and the host bounds that itself. A host that fails exits.
async fn spawn_session(
    project: &Path,
    socket: PathBuf,
    idle_timeout: Option<Duration>,
) -> Result<EditorHostResponse, Error> {
    let _span = tracing::info_span!(
        target: "acacia::editor_cli",
        "spawn_editor_host",
        project = %project.display(),
    )
    .entered();
    let started = std::time::Instant::now();
    if socket.try_exists()? {
        return Err(Error::SocketAlreadyExists { path: socket });
    }
    let directory = editor_dir(project);
    std::fs::create_dir_all(&directory)?;
    let staging_log = staging_log_path(&directory);
    let stderr = std::fs::File::create(&staging_log)?;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command
        .args(["internal", "editor-host", "--project"])
        .arg(project)
        .arg("--socket")
        .arg(&socket)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr)
        // A group of its own, so Ctrl-C at this command's terminal stops only this.
        .process_group(0);
    if let Some(idle_timeout) = idle_timeout {
        command.arg("--idle-timeout").arg(idle_timeout.as_secs().to_string());
    }
    acacia_process_supervisor::propagate_trace_env(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = std::fs::remove_file(&staging_log);
            return Err(error.into());
        }
    };
    let log = rename_host_log(staging_log, &directory, child.id());
    tracing::info!(
        target: "acacia::editor_cli",
        pid = child.id(),
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "editor-host process spawned"
    );
    let mut client = EditorClient::targeted(socket.clone(), Some(project.to_owned()));
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(Error::HostExitedDuringStartup {
                status,
                stderr: std::fs::read_to_string(&log).unwrap_or_default().trim().to_owned(),
                log,
            });
        }
        let answers = find_editor(project)?
            .and_then(|editor| editor.record)
            .is_some_and(|record| record.pid == child.id() && record.endpoint.is_some());
        if answers
            && let Ok(mut response) = client
                .invoke(
                    acacia_editor_protocol::routes::api::AGENTIC_SESSION,
                    serde_json::json!({}),
                )
                .await
            && response.is_success()
        {
            let mut registration: SessionRegistration =
                serde_json::to_value(&response.value).and_then(serde_json::from_value)?;
            registration.socket = Some(socket);
            let value = serde_json::to_value(&registration)?;
            response.value = Some(acacia_editor_protocol::EditorHostValue::from_json(value));
            return Ok(response);
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

#[cfg(test)]
#[path = "../tests/interface/lifecycle.rs"]
mod tests;
