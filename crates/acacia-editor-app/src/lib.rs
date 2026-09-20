extern crate acacia_editor_ui;

use acacia_app::App;
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
use acacia_editor_host::startup::paths;
use acacia_runtime::application::{ApplicationPlugin, APPLICATION_PLUGINS};
use acacia_runtime::{AppBootInfo, NativeScriptHost};

mod chrome;
mod native_dialogs;
mod native_windows;
mod services;
mod startup;
mod surfaces;

#[acacia_runtime::application::linkme::distributed_slice(APPLICATION_PLUGINS)]
#[linkme(crate = acacia_runtime::application::linkme)]
static EDITOR: ApplicationPlugin = ApplicationPlugin {
    name: "acacia-editor",
    install,
};

fn install(app: &mut App, _: &AppBootInfo) -> Result<(), String> {
    let startup = startup::EditorStartup::default();
    if let Err(error) = install_editor(app, startup.clone()) {
        startup.failed(error.clone());
        return Err(error);
    }
    startup::install(app, startup);
    Ok(())
}

fn install_editor(app: &mut App, startup: startup::EditorStartup) -> Result<(), String> {
    let project = paths::startup_project_path_from(
        std::env::args_os().skip(1),
        std::env::var_os("ACACIA_EDITOR_PROJECT"),
        || {
            paths::resolve_default_project_path_from_executable(
                std::env::current_exe().ok().as_deref(),
                &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../samples/sample-3d-minimal"),
            )
        },
    );
    let (logs, receiver) = acacia_console::LogCollector::channel();
    app.add_resource(acacia_runtime::application::subscribe_logs(logs));
    let thread =
        SessionThread::spawn_services(move || services::create(&project, receiver, &startup))
            .map_err(|error| error.to_string())?;
    app.add_resource(thread.handle());
    app.add_resource(thread);
    chrome::install(app);
    app.add_resource(acacia_editor_ui::authoring::EditorAuthoring::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::authoring::EditorAuthoring>(app)?;
    app.add_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    app.add_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    app.add_resource(acacia_editor_ui::profiler::EditorProfiler::default());
    native_windows::install(app);
    native_dialogs::install(app);
    surfaces::install(app);
    NativeScriptHost::expose_resource::<acacia_editor_ui::dock::EditorDock>(app)?;
    NativeScriptHost::expose_resource::<SessionHandle>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::WindowMenus>(app)?;
    NativeScriptHost::expose_resource::<acacia_window::Windows>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::profiler::EditorProfiler>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::platform::EditorPlatform>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::surfaces::EditorSurfaces>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::workflow::EditorWorkflow>(app)
}
