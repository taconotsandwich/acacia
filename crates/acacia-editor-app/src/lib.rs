extern crate acacia_editor_ui;

use acacia_app::App;
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
use acacia_editor_host::startup::paths;
use acacia_runtime::application::{ApplicationPlugin, APPLICATION_PLUGINS};
use acacia_runtime::{AppBootInfo, NativeScriptHost};

mod services;
mod surfaces;

#[acacia_runtime::application::linkme::distributed_slice(APPLICATION_PLUGINS)]
#[linkme(crate = acacia_runtime::application::linkme)]
static EDITOR: ApplicationPlugin = ApplicationPlugin {
    name: "acacia-editor",
    install,
};

fn install(app: &mut App, _: &AppBootInfo) -> Result<(), String> {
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
    services::install_logging(logs);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let gpu = app
        .world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map(|gpu| gpu.clone());
    let thread = SessionThread::spawn_services(move || {
        services::create(
            &project,
            receiver,
            #[cfg(feature = "editor-package-acacia-rendering3d")]
            gpu,
        )
    })
    .map_err(|error| error.to_string())?;
    app.add_resource(thread.handle());
    app.add_resource(thread);
    app.add_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    app.add_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    surfaces::install(app);
    NativeScriptHost::expose_resource::<SessionHandle>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::surfaces::EditorSurfaces>(app)?;
    NativeScriptHost::expose_resource::<acacia_editor_ui::workflow::EditorWorkflow>(app)
}
