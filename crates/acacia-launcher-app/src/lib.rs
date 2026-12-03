#![forbid(unsafe_code)]

extern crate acacia_launcher_ui;

use acacia_app::{App, FrameDemand};
use acacia_launcher::LauncherError;
use acacia_launcher::launch::current_editor_package_manifest;
use acacia_launcher::presentation::{LauncherController, notices};
use acacia_launcher::project::template_presets;
use acacia_launcher::store::LauncherStore;
use acacia_launcher_ui::state::LauncherState;
use acacia_runtime::{
    AppBootInfo, NativeScriptHost,
    application::{APPLICATION_PLUGINS, ApplicationPlugin},
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowInputFrames, WindowMenus, Windows};

mod native_dialogs;

#[acacia_runtime::application::linkme::distributed_slice(APPLICATION_PLUGINS)]
#[linkme(crate = acacia_runtime::application::linkme)]
static LAUNCHER: ApplicationPlugin = ApplicationPlugin {
    name: "acacia-launcher",
    install,
};

fn install(app: &mut App, boot: &AppBootInfo) -> Result<(), String> {
    let store = LauncherStore::discover().map_err(|error| error.to_string())?;
    let loaded = store.load_config().map_err(|error| error.to_string())?;
    // Without the editor, or its package list, the launcher still lists and
    // manages projects; the notice says what cannot be done.
    let (manifest, editor_problem) = match current_editor_package_manifest() {
        Ok(manifest) => (manifest, None),
        Err(error) => (None, Some(error)),
    };
    let templates = template_presets().map_err(|error| error.to_string())?;
    let waker = app.world.resource::<FrameDemand>().waker();
    let mut state = LauncherState::new(
        LauncherController::new(store, loaded.config, manifest),
        templates,
        boot.engine_identity.clone(),
    )
    .with_waker(waker);
    for entry in &loaded.set_aside {
        state.tell(notices::set_aside(entry));
    }
    if let Some(error) = editor_problem {
        if let LauncherError::EditorNotFound(path) = &error {
            state.open_blocked = Some(format!("No editor found at {path}"));
        }
        state.tell(notices::editor_problem(&error));
    }
    app.add_resource(state);
    open_window(app.world.resource_mut::<WindowCommands>());
    native_dialogs::install(app);
    NativeScriptHost::expose_resource::<WindowInputFrames>(app)?;
    NativeScriptHost::expose_resource::<WindowCommands>(app)?;
    NativeScriptHost::expose_resource::<WindowMenus>(app)?;
    NativeScriptHost::expose_resource::<Windows>(app)?;
    NativeScriptHost::expose_resource::<LauncherState>(app)
}

/// Open the launcher filling the screen, and never smaller than the project
/// list beside the inspector needs.
fn open_window(window: &mut WindowCommands) {
    window.set_title("Acacia Launcher");
    window.set_min_size_for(PRIMARY_WINDOW_ID, Some([960, 600]));
    window.set_maximized_for(PRIMARY_WINDOW_ID, true);
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
