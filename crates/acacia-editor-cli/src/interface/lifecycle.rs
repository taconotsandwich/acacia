use crate::error::EditorCliError as Error;
use acacia_editor_host::launcher::host_headless;
use acacia_editor_protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostResponse, EditorHostValue,
    agentic::SessionRegistration,
    editor_lock::{EditorEndpoint, EditorLockError, EditorRecord, HostMode, ensure_closed, find_editor},
};
use std::{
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
    let (pid, endpoint) = start_host(project.clone(), socket, idle_timeout).await?;
    let started = serde_json::to_value(SessionRegistration {
        session: endpoint.session,
        mode: HostMode::Headless.as_str().into(),
        pid: Some(pid),
        project: Some(project),
        socket: Some(endpoint.socket),
    })?;
    super::output(EditorHostResponse::success(Some(EditorHostValue::from_json(started))))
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
        let (_, endpoint) = match start_host(project.clone(), None, Some(idle_timeout)).await {
            Err(Error::StartHost(_)) if find_editor(&project)?.is_some() => continue,
            started => started?,
        };
        eprintln!(
            "Started headless session {}; it stops after {} seconds with nothing to do",
            endpoint.session,
            idle_timeout.as_secs()
        );
        return Ok(endpoint.socket);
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

/// Start a session in a host process of its own, and answer with that process
/// and where it answers once any later command can find it.
async fn start_host(
    project: PathBuf,
    socket: Option<PathBuf>,
    idle_timeout: Option<Duration>,
) -> Result<(u32, EditorEndpoint), Error> {
    let span = tracing::info_span!(
        target: "acacia::editor_cli",
        "spawn_editor_host",
        project = %project.display(),
    );
    if socket.is_some() {
        return Err(Error::StartHost(EditorHostError {
            kind: EditorHostErrorKind::InvalidArguments,
            message: "A headless editor the launcher starts chooses its own socket.".into(),
        }));
    }
    let record = tokio::task::spawn_blocking(move || span.in_scope(|| host_headless(project, idle_timeout)))
        .await?
        .map_err(Error::StartHost)?;
    let endpoint = record.endpoint.ok_or(Error::StoppedDuringStartup)?;
    Ok((record.pid, endpoint))
}

#[cfg(test)]
#[path = "../tests/interface/lifecycle.rs"]
mod tests;
