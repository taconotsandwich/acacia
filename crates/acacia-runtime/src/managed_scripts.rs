#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
use acacia_app::App;

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod coreclr;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod input_handlers;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use input_handlers::{InputHandlerInfo, ManagedInputHandlersError, managed_input_handlers};
#[cfg(all(feature = "scripting", feature = "project-tests"))]
mod testing;
#[cfg(all(feature = "scripting", feature = "project-tests"))]
pub use testing::{ManagedTestDispatchError, dispatch_managed_test, managed_test_host_loaded};
#[cfg(not(target_arch = "wasm32"))]
mod native_plugins;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod nativeaot;
#[cfg(all(
    test,
    not(target_arch = "wasm32"),
    feature = "scripting",
    feature = "native-plugin-dylib"
))]
pub(crate) use native_plugins::connect_coreclr_plugin_imports;
#[cfg(feature = "native-plugin-embedded")]
pub(crate) use native_plugins::load_embedded_native_plugins;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(feature = "native-plugin-dylib")]
pub(crate) use native_plugins::load_native_plugins;
#[cfg(feature = "scripting")]
mod play;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod retry;
#[cfg(all(test, feature = "scripting"))]
#[path = "tests/managed_scripts/test_support/mod.rs"]
pub(crate) mod test_support;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use play::{
    ManagedPlayError, ManagedPlayReloadError, ManagedPlayScriptReloadReport, ManagedPlayShutdownError,
    ManagedScriptDetachError, abort_managed_play, attach_managed_play, load_managed_play, managed_play_is_loaded,
    reload_managed_play,
};
#[cfg(feature = "scripting")]
pub use play::{ManagedPlayOwnerError, teardown_managed_play};
#[cfg(feature = "scripting")]
#[allow(unused_imports)]
pub(crate) use play::{
    ManagedPlaySessionOwner, ManagedWebRuntimeResource, activate_managed_play_generation, begin_managed_play_session,
    cancel_managed_play_session_start, register_packaged_managed_play_shutdown,
};

#[cfg(feature = "scripting")]
pub(crate) fn run_registered_script_dispatch_scope(
    world: &mut acacia_ecs::World,
    operation: impl FnOnce(&mut acacia_ecs::World),
) -> Result<(), &'static str> {
    let Some(scope) = world
        .get_resource::<acacia_script_cs::dispatch::ScriptDispatchScope>()
        .map(|scope| *scope)
    else {
        return Err("managed user callback requires ScriptDispatchScope");
    };
    let mut operation = Some(operation);
    let mut invocations = 0usize;
    let mut completed = false;
    let mut callback = |world: &mut acacia_ecs::World| {
        invocations = invocations
            .checked_add(1)
            .expect("script dispatch scope invocation count overflow");
        if let Some(operation) = operation.take() {
            operation(world);
            completed = true;
        }
    };
    let accepted = scope.run(world, &mut callback);
    if invocations == 0 {
        return if accepted {
            Err("ScriptDispatchScope omitted managed user callback")
        } else {
            Err("ScriptDispatchScope rejected managed user callback")
        };
    }
    if invocations != 1 || operation.is_some() {
        panic!("ScriptDispatchScope invoked a managed user mutation more than once");
    }
    assert!(completed, "ScriptDispatchScope swallowed a managed user mutation panic");
    assert!(
        accepted,
        "ScriptDispatchScope rejected an applied managed user mutation"
    );
    Ok(())
}

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub(crate) fn load_managed_scripts(app: &mut App, data_dir: &std::path::Path) -> Result<(), String> {
    let Some(scripts_dir) = data_dir.parent().map(|parent| parent.join("scripts")) else {
        return Ok(());
    };
    if !scripts_dir.exists() {
        return Ok(());
    }
    // A CoreCLR (JIT) build stages a `*.runtimeconfig.json` next to the managed
    // assembly. A self-contained desktop release additionally stages the entire
    // CoreCLR runtime here (libcoreclr/libhostfxr and the framework `.dylib`s);
    // those must never be mistaken for a NativeAOT managed-script library. So
    // when a runtime config is present, host via CoreCLR and skip the native
    // library scan entirely. NativeAOT targets (Android `.so`, iOS static link)
    // stage no runtime config and fall through to the native loader.
    if coreclr::coreclr_runtime_config(&scripts_dir)?.is_some() {
        return coreclr::load_coreclr_scripts(app, &scripts_dir);
    }
    if nativeaot::load_native_scripts(app, &scripts_dir)? {
        Ok(())
    } else {
        let has_files = collect_files(&scripts_dir)
            .map_err(|err| format!("failed to inspect managed scripts: {err}"))?
            .into_iter()
            .next()
            .is_some();
        if has_files {
            Err(format!(
                "scripts were staged in {}, but no managed runtime could be loaded",
                scripts_dir.display()
            ))
        } else {
            Ok(())
        }
    }
}

/// Recursively collect every staged file under the managed scripts directory.
///
/// Directory-ness comes from the directory entry's own type, never from
/// `Path::is_dir`, which follows symbolic links: a directory symlink pointing
/// back at one of its own ancestors is reported as a plain entry rather than
/// descended into, so a link cycle terminates. The result is sorted; both
/// callers that inspect the contents pick the first match by sorted order.
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub(super) fn collect_files(dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>, std::io::Error> {
    acacia_fs::walk_files(dir, acacia_fs::WalkOptions::default())
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "scripting"))]
#[path = "tests/managed_scripts/mod.rs"]
mod tests;
