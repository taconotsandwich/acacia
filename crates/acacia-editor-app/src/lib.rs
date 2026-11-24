#![forbid(unsafe_code)]
#![cfg(feature = "editor-package-acacia-editor")]

extern crate acacia_editor_ui;

mod package_editors;

use std::time::Duration;

use acacia_app::{App, FrameDemand};
use acacia_ecs::Phase;
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
use acacia_editor_protocol::editor_lock::EditorLockError;
use acacia_editor_protocol::startup::StartupStep;
use acacia_runtime::application::{APPLICATION_PLUGINS, ApplicationPlugin};
use acacia_runtime::{AppBootInfo, NativeScriptHost};

mod arguments;
mod asset_images;
mod chrome;
#[cfg(unix)]
mod control;
mod editor_ui_documents;
mod native_dialogs;
mod native_windows;
mod opening;
mod presentation;
mod services;
mod startup;
mod surfaces;

use opening::{Opening, OpeningError};

#[cfg(any(test, feature = "benchmarks"))]
#[allow(dead_code)]
#[path = "tests/editor_driver.rs"]
mod test_driver;

#[cfg(all(
    test,
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-rendering",
    feature = "import-worker-fixtures"
))]
#[path = "tests/shader_graphs.rs"]
mod shader_graph_tests;

#[cfg(feature = "benchmarks")]
pub mod tearoff_workload;

/// The least time between two ticks of the session thread, which advances
/// the visible surfaces and background work only while the session has work:
/// the rate Play runs at in the editor, and the longest a background result
/// waits before the editor draws it.
const SESSION_FRAME_INTERVAL: Duration = Duration::from_millis(33);

#[acacia_runtime::__private::linkme::distributed_slice(APPLICATION_PLUGINS)]
#[linkme(crate = acacia_runtime::__private::linkme)]
static EDITOR: ApplicationPlugin = ApplicationPlugin {
    name: "acacia-editor",
    install,
};

fn install(app: &mut App, _: &AppBootInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let backend = app
        .world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map(|gpu| gpu.backend().name.clone())
        .unwrap_or_default();
    let opening = Opening::from_args(std::env::args_os().skip(1));
    // The start report of a project belongs to the editor that has it open, so
    // an editor refused for that leaves the report alone.
    if let Err(OpeningError::EditorLock(error @ EditorLockError::AlreadyOpen { .. })) = opening {
        return Err(error.into());
    }
    let startup = startup::EditorStartup::from_env(&backend);
    let installed = opening
        .map_err(|error| error.to_string())
        .and_then(|opening| install_editor(app, opening, startup.clone()));
    if let Err(error) = installed {
        startup.failed(error.clone());
        return Err(error.into());
    }
    startup::install(app, startup);
    Ok(())
}

fn install_editor(app: &mut App, opening: Opening, startup: startup::EditorStartup) -> Result<(), String> {
    initialize_editor_registry();
    acacia_editor::project::EnvOverrides::read(|name| std::env::var_os(name)).install();
    let Opening {
        project,
        serve,
        presence,
    } = opening;
    // The viewports render on the device the window presents with, so the UI
    // can sample what they render without the frame leaving the GPU.
    let gpu = app
        .world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map(|gpu| gpu.clone())
        .ok_or("the editor needs the application's GPU device")?;
    let (logs, receiver) = acacia_console::LogCollector::channel();
    app.add_resource(acacia_runtime::application::subscribe_logs(logs));
    #[cfg(unix)]
    let control_project = project.clone();
    // The UI samples the frames the World Views publish where they publish
    // them.
    let sources = surfaces::SurfaceSources::default();
    let published = sources.clone();
    let services_startup = startup.clone();
    let thread = SessionThread::spawn_services(move || {
        services::create(&project, presence, receiver, &services_startup, gpu, published).map_err(Into::into)
    })
    .map_err(|error| error.to_string())?;
    let extensions_startup = startup.clone();
    thread
        .handle()
        .with_services(move |services| services.initialize_extensions(false, &|event| extensions_startup.report(event)))
        .ok_or("Editor session stopped during extension startup")?
        .map_err(|error| error.to_string())?;
    startup.step(StartupStep::Window);
    // The editor draws only when something changed; the session thread says
    // when that was.
    thread
        .handle()
        .run_frames(SESSION_FRAME_INTERVAL, app.world.resource::<FrameDemand>().waker());
    app.add_resource(thread.handle());
    app.add_resource(thread);
    app.add_shutdown_hook("editor session", |world| {
        if let Some(thread) = world.remove_resource::<SessionThread>() {
            thread.stop()?;
        }
        Ok(())
    });
    #[cfg(unix)]
    control::install(app, serve, &control_project).map_err(|error| error.to_string())?;
    #[cfg(feature = "editor-package-acacia-input")]
    acacia_input_editor::play_key_labels::install(app);
    chrome::install(app);
    app.add_resource(acacia_editor_ui::authoring::EditorAuthoring::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::authoring::EditorAuthoring>(app)
        .map_err(|error| error.to_string())?;
    app.add_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    app.add_resource(acacia_editor_ui::thumbnails::EditorThumbnails::default());
    app.add_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    app.add_resource(acacia_editor_ui::profiler::EditorProfiler::default());
    acacia_editor_ui::game_text::install(app);
    native_windows::install(app);
    app.add_exclusive_system(Phase::LateUpdate, acacia_window::engine::keep_logical_sizes);
    native_dialogs::install(app);
    surfaces::install(app, sources);
    asset_images::install(app);
    expose_editor_resources(app).map_err(|error| error.to_string())
}

fn expose_editor_resources(app: &mut App) -> Result<(), acacia_runtime::NativeScriptHostError> {
    NativeScriptHost::expose_resource::<acacia_editor_ui::thumbnails::EditorThumbnails>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::dock::EditorDock>(app)?;
    NativeScriptHost::expose_resource::<SessionHandle>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::WindowMenus>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::Windows>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::WindowCommands>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::profiler::EditorProfiler>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::platform::EditorPlatform>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::surfaces::EditorSurfaces>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::WindowInputFrames>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::TextInputClaims>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::game_text::GameTextInput>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::workflow::EditorWorkflow>(app)
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        register(registry);
        package_editors::register(registry);
    });
}

pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    editor_ui_documents::register(registry);
    presentation::register(registry);
}
