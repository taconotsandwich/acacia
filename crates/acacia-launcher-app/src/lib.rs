#![forbid(unsafe_code)]

extern crate acacia_launcher_ui;

use acacia_app::{App, FrameDemand};
use acacia_launcher::launch::current_editor_package_manifest;
use acacia_launcher::presentation::LauncherController;
use acacia_launcher::project::template_presets;
use acacia_launcher::store::LauncherStore;
use acacia_launcher_ui::state::LauncherState;
use acacia_runtime::{
    AppBootInfo, NativeScriptHost,
    application::{APPLICATION_PLUGINS, ApplicationPlugin},
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowInputFrames};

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
    let manifest = current_editor_package_manifest().map_err(|error| error.to_string())?;
    let templates = template_presets().map_err(|error| error.to_string())?;
    let waker = app.world.resource::<FrameDemand>().waker();
    app.add_resource(
        LauncherState::new(
            LauncherController::new(store, loaded.config, manifest),
            templates,
            boot.engine_identity.clone(),
        )
        .with_waker(waker),
    );
    open_window(app.world.resource_mut::<WindowCommands>());
    native_dialogs::install(app);
    NativeScriptHost::expose_resource::<WindowInputFrames>(app)?;
    NativeScriptHost::expose_resource::<WindowCommands>(app)?;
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
