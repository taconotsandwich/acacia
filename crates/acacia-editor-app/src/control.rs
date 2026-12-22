use acacia_app::App;
use acacia_core::Resource;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_protocol::control::ControlGuard;
use acacia_paths::runtime::{editor_control_socket_name, ensure_runtime_dir, process_control_socket_name};
use std::path::{Path, PathBuf};

use crate::arguments::ControlSocket;

#[derive(Debug)]
pub enum ControlInstallError {
    RuntimeDir(std::io::Error),
    StartEndpoint { path: PathBuf, source: std::io::Error },
}

impl std::fmt::Display for ControlInstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RuntimeDir(source) => write!(f, "prepare the editor control endpoint: {source}"),
            Self::StartEndpoint { path, source } => {
                write!(f, "start editor control endpoint {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ControlInstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::RuntimeDir(source) | Self::StartEndpoint { source, .. } => Some(source),
        }
    }
}

struct LiveControl(ControlGuard);
impl Resource for LiveControl {}

/// Open the control endpoint `socket` asks for. The default one is named after
/// `project`, the project the editor started on. An editor that asks for none
/// still opens one named after this process, so `acacia editor live` can find
/// it; that one failing costs a warning, not the editor.
pub fn install(app: &mut App, socket: Option<ControlSocket>, project: &Path) -> Result<(), ControlInstallError> {
    let requested = socket.is_some();
    let opened = open(app, socket, project);
    match opened {
        Err(error) if !requested => {
            tracing::warn!(%error, "editor control endpoint unavailable");
            Ok(())
        }
        opened => opened,
    }
}

fn open(app: &mut App, socket: Option<ControlSocket>, project: &Path) -> Result<(), ControlInstallError> {
    let runtime_dir = || ensure_runtime_dir().map_err(ControlInstallError::RuntimeDir);
    let path = match socket {
        None => runtime_dir()?.join(process_control_socket_name()),
        Some(ControlSocket::At(path)) => path,
        Some(ControlSocket::Default) => runtime_dir()?.join(editor_control_socket_name(project)),
    };
    let transport = app
        .world
        .resource::<SessionHandle>()
        .start_control(path.clone())
        .map_err(|source| ControlInstallError::StartEndpoint {
            path: path.clone(),
            source,
        })?;
    app.add_resource(LiveControl(transport));
    app.add_shutdown_hook("editor control endpoint", |world| {
        if let Some(LiveControl(transport)) = world.remove_resource::<LiveControl>() {
            drop(transport);
        }
        Ok(())
    });
    tracing::info!(path = %path.display(), "editor control endpoint listening");
    Ok(())
}
