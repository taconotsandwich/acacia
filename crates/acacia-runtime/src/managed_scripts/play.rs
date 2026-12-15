#[cfg(not(target_arch = "wasm32"))]
use std::panic::{AssertUnwindSafe, catch_unwind};

#[cfg(not(target_arch = "wasm32"))]
use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
mod cleanup;
mod detach;
#[cfg(not(target_arch = "wasm32"))]
mod reload;
mod session;
mod shutdown;

/// Error tearing down, aborting, or reloading a managed C# play session.
#[derive(Debug, thiserror::Error)]
pub enum ManagedPlayError {
    #[error("poisoned managed play teardown cannot run during active dispatch")]
    PoisonedTeardownDuringActiveDispatch,
    #[error("poisoned managed play session cannot reload; tear it down first")]
    PoisonedReload,
    #[error("no CoreCLR managed play runtime is loaded")]
    MissingCoreClrRuntime,
    #[error("{0}")]
    InvalidPlayOwner(String),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("failed to resolve script reload callbacks: {0}")]
    ResolveReloadCallbacks(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[error("managed reload mode returned invalid value {raw_mode}")]
    InvalidReloadMode { raw_mode: i32 },
    #[error("{0}")]
    BeginShutdown(String),
    #[error("{0}")]
    ShutdownSequence(String),
    #[error("{0}")]
    ReloadStage(String),
    #[error("{error}; managed reload rollback failed: {rollback}")]
    ReloadRollbackFailed {
        error: String,
        #[source]
        rollback: Box<ManagedPlayError>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
pub use reload::{ManagedPlayScriptReloadReport, reload_managed_play};
pub use shutdown::teardown_managed_play;

#[cfg(any(not(target_arch = "wasm32"), feature = "project-tests"))]
pub(super) use session::validate_managed_play_owner;
pub(crate) use session::{
    ManagedPlaySessionOwner, ManagedWebRuntimeResource, activate_managed_play_generation, begin_managed_play_session,
    cancel_managed_play_session_start, register_packaged_managed_play_shutdown,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::coreclr_host::{claim_coreclr_play_session, shared_coreclr_engine_bridge_dll, shared_coreclr_host};
#[cfg(not(target_arch = "wasm32"))]
use crate::pending_scripts::attach_pending_managed_scripts_report;
#[cfg(not(target_arch = "wasm32"))]
use cleanup::finish_initialized_managed_setup;

#[cfg(not(target_arch = "wasm32"))]
use super::coreclr::{ManagedCoreClrRuntimeResource, coreclr_runtime_config, coreclr_runtime_config_stem};
#[cfg(not(target_arch = "wasm32"))]
use super::retry::ManagedScriptRetrySnapshot;

/// Load CoreCLR managed scripts from a built `scripts_dir` into `app` and attach
/// the loaded world's pending managed scripts, for driving a headless play
/// session outside the normal runtime boot path (e.g. the editor play backend).
///
/// Returns `Ok(true)` when a managed runtime was loaded, `Ok(false)` when the
/// directory has no `*.runtimeconfig.json` (no managed code to run), and `Err`
/// on a load failure. [`acacia_script_cs::ScriptingPlugin`] must already be
/// added to `app` so the resolved dispatchers are wired into the scheduler, and
/// the world must already be loaded so pending script fields exist to attach.
///
/// The CoreCLR runtime is process-global: only one managed play session can be
/// initialized per process, and all calls must occur on the same thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn setup_managed_play(
    app: &mut App,
    scripts_dir: &std::path::Path,
    settings: &[acacia_app::settings::SettingsFile],
) -> Result<bool, acacia_script_cs::hosting::runtime::ScriptingError> {
    let Some(runtime_config) = coreclr_runtime_config(scripts_dir)
        .map_err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed)?
    else {
        return Ok(false);
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        return Err(acacia_script_cs::hosting::runtime::ScriptingError::AssemblyNotFound(
            runtime_config.display().to_string(),
        ));
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    if !assembly.is_file() {
        return Ok(false);
    }
    if !engine_dll.is_file() {
        return Err(acacia_script_cs::hosting::runtime::ScriptingError::AssemblyNotFound(
            engine_dll.display().to_string(),
        ));
    }
    if app.world.get_resource::<ManagedCoreClrRuntimeResource>().is_some() {
        return Err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "a CoreCLR managed runtime is already loaded in this world".to_string(),
        ));
    }

    let play_lease =
        claim_coreclr_play_session().map_err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed)?;
    let owner =
        begin_managed_play_session().map_err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed)?;
    app.world.insert_resource(ManagedPlaySessionOwner(owner));
    let host = shared_coreclr_host(&runtime_config, acacia_script_cs::hosting::abi::ManagedHostKind::Editor)
        .map_err(|error| abort_managed_play_session(&mut app.world, owner, error))?;
    let engine_bridge_dll = shared_coreclr_engine_bridge_dll(&engine_dll)
        .map_err(|error| abort_managed_play_session(&mut app.world, owner, error))?;
    // Play loads the game assembly from the engine's own load context, so the
    // engine's hooks reach its imports.
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    super::native_plugins::connect_coreclr_plugin_imports(app, host, &engine_bridge_dll)
        .map_err(|error| abort_managed_play_session(&mut app.world, owner, error))?;
    let play_dispatcher = host
        .resolve_play_dispatcher(&engine_bridge_dll)
        .map_err(|error| abort_managed_play_session(&mut app.world, owner, error))?;
    let setup_lease = play_lease.clone();
    app.world.insert_resource(play_dispatcher);
    if let Ok(hooks) = host.resolve_ffi_metrics_hooks(&engine_bridge_dll) {
        app.world.insert_resource(hooks);
    }
    app.world.insert_resource(ManagedCoreClrRuntimeResource {
        host,
        engine_dll: engine_bridge_dll.clone(),
        #[cfg(feature = "project-tests")]
        entry_assembly: None,
        play_lease: Some(play_lease),
        unload_gameplay_assembly: true,
    });

    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&app.world);
    let setup_result = catch_unwind(AssertUnwindSafe(|| {
        let (dispatcher, data_dispatcher) = acacia_script_cs::ffi::world_ptr::enter_world(&mut app.world, |scope| {
            activate_managed_play_generation(scope)
                .map_err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed)?;
            if let Err(error) = host.initialize_gameplay_assembly(&engine_bridge_dll, &assembly) {
                return Err(managed_load_error(error));
            }
            host.resolve_dispatchers(&engine_bridge_dll)
        })
        .ok_or(acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1))??;
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);

        cache_play_data(&mut app.world)
            .map_err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed)?;
        acacia_script_cs::ffi::data_asset::pre_cache_settings_tables(&mut app.world, settings).map_err(|error| {
            acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(error.to_string())
        })?;

        let attach = attach_pending_managed_scripts_report(&mut app.world);
        if attach.failed > 0 {
            let detail = if attach.failed_details.is_empty() {
                attach.attempted_names.join(", ")
            } else {
                attach.failed_details.join("; ")
            };
            return Err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(
                format!(
                    "failed to attach {}/{} authored managed script(s): {}",
                    attach.failed, attach.attempted, detail
                ),
            ));
        }
        acacia_script_cs::reconcile_managed_lifecycle_graph(app);
        Ok(())
    }));
    let result = finish_initialized_managed_setup(setup_result, || {
        cleanup_loaded_managed_play_setup(&mut app.world, &retry_snapshot)
    });
    drop(setup_lease);
    result?;
    Ok(true)
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_load_error(
    fallback: acacia_script_cs::hosting::runtime::ScriptingError,
) -> acacia_script_cs::hosting::runtime::ScriptingError {
    acacia_script_cs::play_load_error::take().map_or(
        fallback,
        acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn abort_managed_play_session(
    world: &mut acacia_ecs::World,
    owner: u64,
    error: acacia_script_cs::hosting::runtime::ScriptingError,
) -> acacia_script_cs::hosting::runtime::ScriptingError {
    cancel_managed_play_session_start(world, owner);
    error
}

#[cfg(not(target_arch = "wasm32"))]
fn cleanup_loaded_managed_play_setup(
    world: &mut acacia_ecs::World,
    retry_snapshot: &ManagedScriptRetrySnapshot,
) -> Result<(), String> {
    acacia_scripting_core::dispatch::block_managed_play_service_starts();
    let cleanup = teardown_managed_play(world)
        .map(|_| ())
        .map_err(|error| error.to_string());
    retry_snapshot.restore(world);
    cleanup
}

#[cfg(not(target_arch = "wasm32"))]
pub fn managed_play_is_loaded(world: &acacia_ecs::World) -> bool {
    world.get_resource::<ManagedCoreClrRuntimeResource>().is_some()
        && session::validate_managed_play_owner(world, "inspect managed play state").is_ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn abort_managed_play(world: &mut acacia_ecs::World) -> Result<bool, ManagedPlayError> {
    if world.get_resource::<ManagedPlaySessionOwner>().is_none() {
        return Ok(false);
    }
    teardown_managed_play(world)?;
    Ok(true)
}

#[cfg(test)]
pub(super) fn reset_managed_play_for_tests() {
    session::reset_managed_play_for_tests();
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/managed_scripts/play/mod.rs"]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
fn cache_play_data(world: &mut acacia_ecs::World) -> Result<(), String> {
    if world.get_resource::<acacia_loader::AssetServer>().is_some() {
        acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(world, None).map_err(|error| error.to_string())?;
    }
    Ok(())
}
