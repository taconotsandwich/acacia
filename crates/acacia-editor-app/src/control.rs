use acacia_app::App;
use acacia_core::Resource;
use acacia_editor_host::{control::ControlGuard, session_thread::SessionHandle};
use std::path::PathBuf;

struct LiveControl(ControlGuard);
impl Resource for LiveControl {}

pub fn install(app: &mut App, path: Option<PathBuf>) -> Result<(), String> {
    let Some(path) = path else { return Ok(()) };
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
