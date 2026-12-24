use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_window::engine::{LogicalSizes, track_logical_sizes};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowState, WindowTheme, Windows};

#[derive(Default)]
struct DocumentChrome {
    current: Option<(String, bool)>,
}
impl Resource for DocumentChrome {}

pub fn install(app: &mut acacia_app::App) {
    app.add_resource(DocumentChrome::default());
    track_main_window(&mut app.world);
    let (title, _) = document_chrome(&app.world);
    if let Some(mut window) = app.world.get_resource_mut::<WindowState>() {
        window.title = title.clone();
        window.theme = WindowTheme::Dark;
    }
    if let Some(mut windows) = app.world.get_resource_mut::<Windows>()
        && let Some(primary) = windows.primary_mut()
    {
        primary.title = title;
        primary.theme = WindowTheme::Dark;
    }
    let mut commands = app.world.resource_mut::<WindowCommands>();
    commands.set_theme_for(PRIMARY_WINDOW_ID, WindowTheme::Dark);
    commands.set_maximized_for(PRIMARY_WINDOW_ID, true);
    app.add_exclusive_system(Phase::LateUpdate, sync);
}

const DEFAULT_UNTITLED_WORLD_PATH: &str = "assets/worlds/untitled.acacia";

/// The smallest the editor's main window can be made, in logical pixels.
const MIN_LOGICAL_SIZE: [u32; 2] = [1100, 720];

/// Hold the main window to the editor's sizes: no smaller than
/// [`MIN_LOGICAL_SIZE`], and opening at the default size of the editor's own
/// project.
fn track_main_window(world: &mut World) {
    let sizes = LogicalSizes::of_primary(world, MIN_LOGICAL_SIZE);
    track_logical_sizes(world, PRIMARY_WINDOW_ID, sizes);
}

fn window_title(snapshot: &acacia_editor::state::EditorPanelSnapshot) -> String {
    let project = snapshot.project_name.trim();
    if project.is_empty() || project == "No Project" {
        return "Acacia".into();
    }
    if !snapshot.can_save_world && snapshot.world_document_path.is_none() {
        return project.to_owned();
    }
    let world = world_document_title(snapshot.world_document_path.as_deref(), &snapshot.project_path);
    format!("{project} — {world}")
}

fn world_document_title(world_document_path: Option<&str>, project_path: &str) -> String {
    let Some(raw_path) = world_document_path.map(str::trim).filter(|path| !path.is_empty()) else {
        return "Untitled".into();
    };
    if raw_path == DEFAULT_UNTITLED_WORLD_PATH {
        let saved_on_disk = !project_path.is_empty() && std::path::Path::new(project_path).join(raw_path).is_file();
        if !saved_on_disk {
            return "Untitled".into();
        }
    }
    std::path::Path::new(raw_path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "Untitled".into())
}

fn document_chrome(world: &World) -> (String, bool) {
    let snapshot = world.resource::<SessionHandle>().read();
    (window_title(&snapshot.snapshot), snapshot.snapshot.is_world_dirty)
}

fn sync(world: &mut World) {
    let current = document_chrome(world);
    if world.resource::<DocumentChrome>().current.as_ref() == Some(&current) {
        return;
    }
    let mut commands = world.resource_mut::<WindowCommands>();
    commands.set_title(&current.0);
    commands.set_document_edited_for(PRIMARY_WINDOW_ID, current.1);
    world.resource_mut::<DocumentChrome>().current = Some(current);
}

#[cfg(test)]
#[path = "tests/chrome.rs"]
mod tests;
