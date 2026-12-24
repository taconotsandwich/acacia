use std::path::Path;

#[cfg(test)]
#[path = "../../acacia-engine-packages/src/tests/managed/test_fixture.rs"]
mod managed_engine_test_fixture;

#[cfg(any(test, feature = "test-support"))]
use acacia_app::MinimalPlugins;
use acacia_app::console_plugin::LogReceiverResource;
use acacia_app::{App, ConsolePlugin};
#[cfg(any(test, feature = "test-support"))]
use acacia_node::NodePlugin;
use acacia_script_cs::ScriptingPlugin;
use acacia_scripting_ffi::ffi::debug::init_log_collector;

use super::session::ScriptingState;

#[cfg(any(test, feature = "test-support"))]
pub(super) fn build_node_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    acacia_spline::engine::install_splines(&mut app.world);
    app
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn build_scripting_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    acacia_spline::engine::install_splines(&mut app.world);
    install_scripting(&mut app, true);
    app
}

/// Install the managed scripting runtime. `packages_for_scripts` installs the
/// linked packages whose state scripts read also when the project's packages
/// leave them out.
pub(super) fn install_scripting(app: &mut App, packages_for_scripts: bool) {
    acacia_runtime::retain_managed_pinvoke_exports();
    // The player's assembly already carries the scripting runtime.
    if app
        .world
        .get_resource::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .is_none()
    {
        acacia_runtime::package_ffi::register();
        app.add_plugin(ScriptingPlugin);
    }
    app.add_plugin(ConsolePlugin);
    // The scripting FFI reads the linked packages' state, such as the raw
    // device state of `Input`, so each installs for scripts.
    super::session_extension::install(app, packages_for_scripts);
    acacia_runtime::install_pending_script_attach_pass(app);
}

pub(super) fn load_scripting(
    app: &mut App,
    scripts_dir: &Path,
    settings: &[acacia_app::settings::SettingsFile],
) -> Result<Option<ScriptingState>, String> {
    check_editor_managed_engine(scripts_dir)?;

    // Capture C# Debug.Log output for the editor console. The collector is
    // process-global, but each play session installs its own receiver.
    let receiver = init_log_collector();
    app.world.insert_resource(LogReceiverResource(receiver));

    match acacia_runtime::load_managed_play(app, scripts_dir, settings) {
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
// `load_managed_play`, which distinguishes "no managed code to run" from a
// genuinely missing engine assembly.
fn check_editor_managed_engine(scripts_dir: &Path) -> Result<(), String> {
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    if !engine_dll.is_file() || acacia_engine_packages::is_editor_managed_engine_assembly(&engine_dll) {
        return Ok(());
    }
    Err(format!(
        "{} was found but is not an editor build of Acacia.Engine \
         (Acacia.Engine.ReloadBridge is missing); rebuild it with -p:AcaciaEditor=true",
        engine_dll.display()
    ))
}

#[cfg(test)]
#[path = "tests/app_stack/mod.rs"]
mod tests;
