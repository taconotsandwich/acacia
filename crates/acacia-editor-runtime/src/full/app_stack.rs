use std::path::Path;

#[cfg(test)]
#[path = "../../../acacia-engine-packages/src/tests/managed/test_fixture.rs"]
mod managed_engine_test_fixture;

#[cfg(test)]
use acacia_app::MinimalPlugins;
use acacia_app::console_plugin::LogReceiverResource;
use acacia_app::{App, ConsolePlugin};
#[cfg(test)]
use acacia_node::NodePlugin;
#[cfg(all(test, feature = "editor-package-acacia-physics2d"))]
use acacia_physics2d_rapier::PhysicsPlugin2D;
#[cfg(all(test, feature = "editor-package-acacia-physics3d"))]
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_script_cs::ScriptingPlugin;
use acacia_scripting_ffi::ffi::debug::init_log_collector;

#[cfg(feature = "editor-package-acacia-input")]
use super::input;
use super::session::ScriptingState;

#[cfg(test)]
pub(super) fn build_physics_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    #[cfg(feature = "editor-package-acacia-physics3d")]
    app.add_plugin(PhysicsPlugin3D);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(PhysicsPlugin2D);
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(acacia_ui::UiPlugin);
    app
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[path = "app_stack/gpu.rs"]
mod gpu;
#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) use gpu::create_offscreen_gpu;

/// The shader library this crate's build bakes for every backend the editor
/// can run on.
#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn shader_library() -> std::sync::Arc<acacia_shader::ShaderLibrary> {
    std::sync::Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
        )))
        .expect("editor runtime shader library must be a valid baked artifact"),
    )
}

#[cfg(test)]
pub(super) fn build_scripting_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    install_scripting(&mut app);
    app
}

pub(super) fn install_scripting(app: &mut App) {
    acacia_runtime::retain_managed_pinvoke_exports();
    // The player's assembly already carries the scripting runtime.
    if app
        .world
        .get_resource::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .is_none()
    {
        app.add_plugin(ScriptingPlugin);
    }
    app.add_plugin(ConsolePlugin);
    // The scripting input FFI reads raw device state from an `InputResource`.
    // The backend feeds queued transitions through the production input provider.
    #[cfg(feature = "editor-package-acacia-input")]
    input::install_input_resource(app);
    acacia_runtime::install_pending_script_attach_pass(app);
}

pub(super) fn setup_scripting(
    app: &mut App,
    scripts_dir: &Path,
    settings: &[acacia_app::settings::SettingsFile],
) -> Result<Option<ScriptingState>, String> {
    check_editor_managed_engine(scripts_dir)?;

    // Capture C# Debug.Log output for the editor console. The collector is
    // process-global, but each play session installs its own receiver.
    let receiver = init_log_collector();
    app.world.insert_resource(LogReceiverResource(receiver));

    match acacia_runtime::setup_managed_play(app, scripts_dir, settings) {
        Ok(true) => Ok(Some(ScriptingState::default())),
        Ok(false) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

// Editor play hosts the project's scripts against the `Acacia.Engine.dll`
// staged next to them, and drives reload through `Acacia.Engine.ReloadBridge` --
// a type only the `-p:AcaciaEditor=true` build compiles in. A stale non-editor
// build otherwise loads fine and fails much later as a raw TypeLoad inside the
// managed bootstrap, so diagnose the flavor here. An absent assembly is left to
// `setup_managed_play`, which distinguishes "no managed code to run" from a
// genuinely missing engine assembly.
fn check_editor_managed_engine(scripts_dir: &Path) -> Result<(), String> {
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    if !engine_dll.is_file()
        || acacia_engine_packages::is_editor_managed_engine_assembly(&engine_dll)
    {
        return Ok(());
    }
    Err(format!(
        "{} was found but is not an editor build of Acacia.Engine \
         (Acacia.Engine.ReloadBridge is missing); rebuild it with -p:AcaciaEditor=true",
        engine_dll.display()
    ))
}

#[cfg(test)]
#[path = "../tests/full/app_stack/mod.rs"]
mod tests;
