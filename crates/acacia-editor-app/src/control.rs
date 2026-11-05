use acacia_app::App;
use acacia_core::Resource;
use acacia_editor_host::{control::ControlGuard, session_thread::SessionHandle};
use acacia_paths::runtime::{editor_control_socket_name, ensure_runtime_dir};
use std::path::Path;

use crate::arguments::ControlSocket;

struct LiveControl(ControlGuard);
impl Resource for LiveControl {}

/// Open the control endpoint `socket` asks for. The default one is named after
/// `project`, the project the editor started on. An editor that asks for none
/// still opens one named after this process, so `acacia editor live` can find
/// it; that one failing costs a warning, not the editor.
pub fn install(app: &mut App, socket: Option<ControlSocket>, project: &Path) -> Result<(), String> {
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

fn open(app: &mut App, socket: Option<ControlSocket>, project: &Path) -> Result<(), String> {
    let runtime_dir = || {
        ensure_runtime_dir()
            .map_err(|error| format!("prepare the editor control endpoint: {error}"))
    };
    let path = match socket {
        None => runtime_dir()?.join(format!("acacia-editor-{}.sock", std::process::id())),
        Some(ControlSocket::At(path)) => path,
        Some(ControlSocket::Default) => runtime_dir()?.join(editor_control_socket_name(project)),
    };
    let transport = app
        .world
        .resource::<SessionHandle>()
        .start_control(path.clone())
        .map_err(|error| format!("start editor control endpoint {}: {error}", path.display()))?;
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
