#![forbid(unsafe_code)]

extern crate acacia_launcher_ui;

use acacia_app::{App, AppExit, FrameDemand};
use acacia_ecs::{Phase, Resource, World};
use acacia_launcher::LauncherError;
use acacia_launcher::instance::{LauncherInstance, LauncherInstancePaths, StartLauncherOutcome};
use acacia_launcher::launch::current_editor_package_manifest;
use acacia_launcher::presentation::{LauncherController, notices};
use acacia_launcher::project::template_presets;
use acacia_launcher::store::LauncherStore;
use acacia_launcher_ui::state::LauncherState;
use acacia_runtime::{
    AppBootInfo, NativeScriptHost,
    application::{APPLICATION_PLUGINS, ApplicationPlugin},
};
use acacia_window::{
    PRIMARY_WINDOW_ID, TextInputClaims, WindowCommands, WindowInputFrames, WindowMenus, WindowState, WindowTheme,
    Windows,
};

mod native_dialogs;

#[acacia_runtime::__private::linkme::distributed_slice(APPLICATION_PLUGINS)]
#[linkme(crate = acacia_runtime::__private::linkme)]
static LAUNCHER: ApplicationPlugin = ApplicationPlugin {
    name: "acacia-launcher",
    install,
};

struct ActiveLauncherInstance(LauncherInstance);
impl Resource for ActiveLauncherInstance {}

fn claim_instance(app: &mut App, paths: &LauncherInstancePaths, store: &LauncherStore) -> std::io::Result<bool> {
    let waker = app.world.resource::<FrameDemand>().waker();
    match LauncherInstance::start(paths, store, Some(waker))? {
        StartLauncherOutcome::Primary(instance) => {
            app.add_resource(ActiveLauncherInstance(instance));
            app.add_shutdown_hook("release launcher instance", |world| {
                world.remove_resource::<ActiveLauncherInstance>();
                Ok(())
            });
            app.add_exclusive_system(Phase::EarlyUpdate, handle_route_requests);
            Ok(true)
        }
        StartLauncherOutcome::FocusedExisting => {
            app.world.resource::<AppExit>().request();
            Ok(false)
        }
    }
}

fn handle_route_requests(world: &mut World) {
    let Some(requests) = world
        .get_resource::<ActiveLauncherInstance>()
        .map(|instance| instance.0.take_requests())
    else {
        return;
    };
    if requests.rescan
        && let Some(state) = world.get_resource_mut::<LauncherState>()
    {
        state.rescan();
    }
    if requests.focus
        && let Some(window) = world.get_resource_mut::<WindowCommands>()
    {
        window.focus();
    }
}

fn install(app: &mut App, boot: &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let store = LauncherStore::discover()?;
    match LauncherInstancePaths::discover(store.paths()) {
        Ok(paths) => match claim_instance(app, &paths, &store) {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(error) => tracing::warn!(%error, "could not start launcher control instance"),
        },
        Err(error) => tracing::warn!(%error, "could not resolve launcher control paths"),
    }
    let loaded = store.load_config()?;
    // Without the editor, or its package list, the launcher still lists and
    // manages projects; the notice says what cannot be done.
    let (manifest, editor_problem) = match current_editor_package_manifest() {
        Ok(manifest) => (manifest, None),
        Err(error) => (None, Some(error)),
    };
    let templates = template_presets()?;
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
    if let Some(window) = app.world.get_resource_mut::<WindowState>() {
        window.theme = WindowTheme::Dark;
    }
    if let Some(windows) = app.world.get_resource_mut::<Windows>()
        && let Some(primary) = windows.primary_mut()
    {
        primary.theme = WindowTheme::Dark;
    }
    open_window(app.world.resource_mut::<WindowCommands>());
    app.add_resource(MinSizeScale::default());
    app.add_exclusive_system(Phase::LateUpdate, keep_min_size);
    native_dialogs::install(app);
    expose_launcher_resources(app)?;
    Ok(())
}

fn expose_launcher_resources(app: &mut App) -> Result<(), acacia_runtime::NativeScriptHostError> {
    NativeScriptHost::expose_resource::<WindowInputFrames>(app)?;
    NativeScriptHost::expose_resource::<WindowCommands>(app)?;
    NativeScriptHost::expose_resource::<WindowMenus>(app)?;
    NativeScriptHost::expose_resource::<Windows>(app)?;
    NativeScriptHost::expose_resource::<TextInputClaims>(app)?;
    NativeScriptHost::expose_resource::<acacia_ui_mount::UITextEditQueue>(app)?;
    NativeScriptHost::expose_resource::<LauncherState>(app)
}

/// Open the launcher filling the screen.
fn open_window(window: &mut WindowCommands) {
    window.set_theme(WindowTheme::Dark);
    window.set_title("Acacia Launcher");
    window.set_maximized_for(PRIMARY_WINDOW_ID, true);
}

/// The smallest the launcher can be made, in logical pixels: room for the
/// project list beside the inspector.
const MIN_LOGICAL_SIZE: [u32; 2] = [960, 600];

/// The main window's scale factor when its minimum size was last set.
#[derive(Default)]
struct MinSizeScale(Option<f64>);
impl Resource for MinSizeScale {}

/// Keep the launcher no smaller than [`MIN_LOGICAL_SIZE`]: a window's minimum
/// size is in physical pixels, so it is set again whenever the window's
/// scale factor changes.
fn keep_min_size(world: &mut World) {
    let Some(scale) = world.get_resource::<WindowState>().map(|state| state.scale_factor) else {
        return;
    };
    if world.resource::<MinSizeScale>().0 == Some(scale) {
        return;
    }
    world.resource_mut::<MinSizeScale>().0 = Some(scale);
    let size = MIN_LOGICAL_SIZE.map(|side| (f64::from(side) * scale).round() as u32);
    world
        .resource_mut::<WindowCommands>()
        .set_min_size_for(PRIMARY_WINDOW_ID, Some(size));
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
