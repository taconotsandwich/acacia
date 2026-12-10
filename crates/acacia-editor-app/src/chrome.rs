use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowState, WindowTheme, Windows};

#[derive(Default)]
struct DocumentChrome {
    current: Option<(String, bool)>,
}
impl Resource for DocumentChrome {}

pub fn install(app: &mut acacia_app::App) {
    app.add_resource(DocumentChrome::default());
    let (title, _) = document_chrome(&app.world);
    if let Some(window) = app.world.get_resource_mut::<WindowState>() {
        window.title = title.clone();
        window.theme = WindowTheme::Dark;
    }
    if let Some(windows) = app.world.get_resource_mut::<Windows>()
        && let Some(primary) = windows.primary_mut()
    {
        primary.title = title;
        primary.theme = WindowTheme::Dark;
    }
    let commands = app.world.resource_mut::<WindowCommands>();
    commands.set_theme_for(PRIMARY_WINDOW_ID, WindowTheme::Dark);
    commands.set_min_size_for(PRIMARY_WINDOW_ID, Some([1100, 720]));
    commands.set_maximized_for(PRIMARY_WINDOW_ID, true);
    app.add_exclusive_system(Phase::LateUpdate, sync);
}

fn document_chrome(world: &World) -> (String, bool) {
    let snapshot = world.resource::<SessionHandle>().read();
    let label = acacia_editor::presentation::selection::project_label(&snapshot.snapshot);
    let title = if label == "No Project" {
        "Acacia".into()
    } else {
        format!("{label} — Acacia")
    };
    (title, snapshot.snapshot.is_world_dirty)
}

fn sync(world: &mut World) {
    let current = document_chrome(world);
    if world.resource::<DocumentChrome>().current.as_ref() == Some(&current) {
        return;
    }
    let commands = world.resource_mut::<WindowCommands>();
    commands.set_title(&current.0);
    commands.set_document_edited_for(PRIMARY_WINDOW_ID, current.1);
    world.resource_mut::<DocumentChrome>().current = Some(current);
}
