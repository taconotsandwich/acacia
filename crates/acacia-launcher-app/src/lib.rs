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

mod native_dialogs;

#[acacia_runtime::application::linkme::distributed_slice(APPLICATION_PLUGINS)]
#[linkme(crate = acacia_runtime::application::linkme)]
static LAUNCHER: ApplicationPlugin = ApplicationPlugin {
    name: "acacia-launcher",
    install,
};

fn install(app: &mut App, _: &AppBootInfo) -> Result<(), String> {
    let store = LauncherStore::discover().map_err(|error| error.to_string())?;
    let loaded = store.load_config().map_err(|error| error.to_string())?;
    let manifest = current_editor_package_manifest().map_err(|error| error.to_string())?;
    let templates = template_presets().map_err(|error| error.to_string())?;
    let waker = app.world.resource::<FrameDemand>().waker();
    app.add_resource(
        LauncherState::new(LauncherController::new(store, loaded.config, manifest), templates).with_waker(waker),
    );
    app.world
        .resource_mut::<acacia_window::WindowCommands>()
        .set_title("Acacia Launcher");
    app.world
        .resource_mut::<acacia_window::WindowCommands>()
        .set_min_size_for(acacia_window::PRIMARY_WINDOW_ID, Some([760, 480]));
    native_dialogs::install(app);
    NativeScriptHost::expose_resource::<LauncherState>(app)
}
