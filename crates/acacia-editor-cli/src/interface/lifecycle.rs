use acacia_editor_client::{EditorClient, HostMode, Target};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) fn ephemeral_socket() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "acacia-{}-{nanos:x}-{sequence}.sock",
        std::process::id()
    ))
}

/// Start a session's own host process, and answer once it is serving.
///
/// No deadline: a first start downloads the pinned .NET SDK for as long as the
/// network takes, and the host bounds that itself. A host that fails exits.
pub(super) async fn start_session(project: &Path, socket: Option<PathBuf>) -> Result<(), String> {
    let project = project.canonicalize().map_err(|error| error.to_string())?;
    let socket = socket.unwrap_or_else(ephemeral_socket);
    if socket.try_exists().map_err(|error| error.to_string())? {
        return Err(format!(
            "Socket {} already exists; select it explicitly or choose a new path",
            socket.display()
        ));
    }
    let directory = project.join(".acacia/editor/sessions");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let log = directory.join(format!("host-{}.log", std::process::id()));
    let stderr = std::fs::File::create(&log).map_err(|error| error.to_string())?;
    let mut child =
        std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
            .args(["internal", "editor-host", "--project"])
            .arg(&project)
            .arg("--socket")
            .arg(&socket)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(stderr)
            .spawn()
            .map_err(|error| error.to_string())?;
    let mut client = EditorClient::targeted(
        socket.clone(),
        Target {
            mode: HostMode::Headless,
            project: Some(project),
            session: None,
        },
    );
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Err(format!(
                "Headless host exited {status}; see {}",
                log.display()
            ));
        }
        if let Ok(Ok(response)) = tokio::time::timeout(
            Duration::from_millis(500),
            client.invoke("agentic.session", json!({})),
        )
        .await
        {
            if response.is_success() {
                let mut response = response;
                let mut value =
                    serde_json::to_value(&response.value).map_err(|error| error.to_string())?;
                if value["pid"] != child.id() {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Another host owns the requested socket".into());
                }
                value["socket"] = json!(socket);
                response.value = Some(acacia_editor_protocol::EditorHostValue::from_json(value));
                return super::output(response);
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
