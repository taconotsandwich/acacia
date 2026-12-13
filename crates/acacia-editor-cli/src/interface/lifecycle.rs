use acacia_editor_client::{EditorClient, HostMode, Target, registered_sessions};
use acacia_editor_protocol::{
    EditorHostResponse,
    agentic::{SessionRegistration, session_record_path, sessions_dir},
};
use acacia_file_lock::FileLock;
use std::{
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a session started for a detached run waits for more work. Nobody is
/// holding it open, and its results stay readable after it has stopped.
const DETACHED_IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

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
) -> Result<(), String> {
    let project = project.canonicalize().map_err(|error| error.to_string())?;
    super::output(spawn_session(&project, socket.unwrap_or_else(ephemeral_socket), idle_timeout).await?)
}

/// The socket of the session detached work belongs to: the one already serving
/// `project`, or one started now, which stops itself when it runs out of work.
pub(super) async fn session_for_detached_run(
    project: &Path,
    idle_timeout: Option<Duration>,
) -> Result<PathBuf, String> {
    let project = project.canonicalize().map_err(|error| error.to_string())?;
    let directory = sessions_dir(&project);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let starting = std::fs::File::create(directory.join("starting.lock")).map_err(|error| error.to_string())?;
    // Until the new session is registered, so that detached runs started together
    // share one session instead of each editing a world of its own. Nothing else
    // on this thread has anything to do while waiting.
    let _starting = FileLock::lock(starting).map_err(|error| error.to_string())?;
    let target = Target {
        mode: HostMode::Headless,
        project: Some(project.clone()),
        session: None,
    };
    let sessions = registered_sessions(&target).await?;
    match sessions.as_slice() {
        [] => {}
        [session] => return Ok(session.socket_path().to_owned()),
        _ => return Err("Multiple editor sessions match; specify --session or --socket".into()),
    }
    let idle_timeout = idle_timeout.unwrap_or(DETACHED_IDLE_TIMEOUT);
    let socket = ephemeral_socket();
    let started = spawn_session(&project, socket.clone(), Some(idle_timeout)).await?;
    let started: SessionRegistration = serde_json::to_value(&started.value)
        .and_then(serde_json::from_value)
        .map_err(|error| error.to_string())?;
    eprintln!(
        "Started headless session {}; it stops after {} seconds with nothing to do",
        started.session,
        idle_timeout.as_secs()
    );
    Ok(socket)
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

/// Start a session's own host process, and answer once it is serving and any
/// later command can find it.
///
/// No deadline: a first start downloads the pinned .NET SDK for as long as the
/// network takes, and the host bounds that itself. A host that fails exits.
async fn spawn_session(
    project: &Path,
    socket: PathBuf,
    idle_timeout: Option<Duration>,
) -> Result<EditorHostResponse, String> {
    let _span = tracing::info_span!(
        target: "acacia::editor_cli",
        "spawn_editor_host",
        project = %project.display(),
    )
    .entered();
    let started = std::time::Instant::now();
    if socket.try_exists().map_err(|error| error.to_string())? {
        return Err(format!(
            "Socket {} already exists; select it explicitly or choose a new path",
            socket.display()
        ));
    }
    let directory = sessions_dir(project);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let staging_log = staging_log_path(&directory);
    let stderr = std::fs::File::create(&staging_log).map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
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
            return Err(error.to_string());
        }
    };
    let log = rename_host_log(staging_log, &directory, child.id());
    tracing::info!(
        target: "acacia::editor_cli",
        pid = child.id(),
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "editor-host process spawned"
    );
    let mut client = EditorClient::targeted(
        socket.clone(),
        Target {
            mode: HostMode::Headless,
            project: Some(project.to_owned()),
            session: None,
        },
    );
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Err(format!(
                "Headless host exited {status}: {}\nThe full log is {}",
                std::fs::read_to_string(&log).unwrap_or_default().trim(),
                log.display()
            ));
        }
        if let Ok(Ok(response)) = tokio::time::timeout(
            Duration::from_millis(500),
            client.invoke("agentic.session", serde_json::json!({})),
        )
        .await
            && response.is_success()
        {
            let mut response = response;
            let mut registration: SessionRegistration = serde_json::to_value(&response.value)
                .and_then(serde_json::from_value)
                .map_err(|error| error.to_string())?;
            if registration.pid != Some(child.id()) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Another host owns the requested socket".into());
            }
            // The host answers before it registers, and a session nothing
            // can find is not yet started.
            if session_record_path(project, &registration.session).exists() {
                registration.socket = Some(socket);
                let value = serde_json::to_value(&registration).map_err(|error| error.to_string())?;
                response.value = Some(acacia_editor_protocol::EditorHostValue::from_json(value));
                return Ok(response);
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_log_rename_keeps_open_child_stderr_connected_to_host_pid_file() {
        let dir = tempfile::tempdir().unwrap();
        let staging = staging_log_path(dir.path());
        let stderr = std::fs::File::create(&staging).unwrap();
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "printf 'host-warning-line\\n' >&2"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(stderr)
            .spawn()
            .unwrap();
        let host_pid = child.id();
        let renamed = rename_host_log(staging.clone(), dir.path(), host_pid);
        assert!(child.wait().unwrap().success());
        assert_eq!(renamed, dir.path().join(format!("host-{host_pid}.log")));
        assert!(renamed.exists());
        assert!(!staging.exists());
        let text = std::fs::read_to_string(&renamed).unwrap();
        assert!(text.contains("host-warning-line"), "log contents: {text}");
    }
}
