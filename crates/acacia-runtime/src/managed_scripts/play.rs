#[cfg(not(target_arch = "wasm32"))]
use std::panic::{AssertUnwindSafe, catch_unwind};

#[cfg(not(target_arch = "wasm32"))]
use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
mod cleanup;
mod detach;
mod error;
#[cfg(not(target_arch = "wasm32"))]
mod reload;
mod session;
mod shutdown;

#[cfg(not(target_arch = "wasm32"))]
pub use error::ManagedPlayReloadError;
pub use error::{ManagedPlayError, ManagedPlayOwnerError, ManagedPlayShutdownError, ManagedScriptDetachError};

#[cfg(not(target_arch = "wasm32"))]
pub use reload::{ManagedPlayScriptReloadReport, reload_managed_play, reload_managed_play_with};
pub use shutdown::teardown_managed_play;

#[cfg(any(not(target_arch = "wasm32"), feature = "project-tests"))]
pub(super) use session::validate_managed_play_owner;
// Outside the session, only the browser runtime, project tests and unit tests
// name the web runtime marker.
#[cfg(any(target_arch = "wasm32", feature = "project-tests", test))]
pub(crate) use session::ManagedWebRuntimeResource;
pub(crate) use session::{
    ManagedPlaySessionOwner, activate_managed_play_generation, begin_managed_play_session,
    cancel_managed_play_session_start, register_packaged_managed_play_shutdown,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::coreclr_host::{claim_coreclr_play_session, shared_coreclr_engine_bridge_dll, shared_coreclr_host};
#[cfg(not(target_arch = "wasm32"))]
use crate::pending_script_diagnostics::report_changed_diagnostic;
#[cfg(not(target_arch = "wasm32"))]
use crate::pending_scripts::attach_pending_managed_scripts_report;
#[cfg(not(target_arch = "wasm32"))]
use cleanup::finish_initialized_managed_setup;

#[cfg(not(target_arch = "wasm32"))]
use super::coreclr::{ManagedCoreClrRuntimeResource, coreclr_runtime_config, coreclr_runtime_config_stem};
#[cfg(not(target_arch = "wasm32"))]
use super::retry::ManagedScriptRetrySnapshot;

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct SessionSettingsFiles(pub(super) Vec<acacia_app::SettingsEntry>);
#[cfg(not(target_arch = "wasm32"))]
impl acacia_ecs::Resource for SessionSettingsFiles {}

/// Load the C# scripts built into `scripts_dir` into `app`, for a Play session
/// a host drives outside the player's own boot, such as the editor's.
///
/// The session's world loads next, and [`attach_managed_play`] attaches its
/// scripts last, as the player's boot does. The load registers the script names
/// and data asset types the assembly declares, which a scene is checked against
/// when it loads. [`acacia_script_cs::ScriptingPlugin`] must already be added,
/// so the resolved dispatchers are wired into the scheduler.
///
/// Returns `Ok(false)` when the directory holds no managed code to run: no
/// `*.runtimeconfig.json`, or no assembly beside it.
///
/// The CoreCLR runtime is process-global: one managed play session at a time
/// owns it, and all calls must occur on the same thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_managed_play(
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
    app.world.insert_resource(ManagedPlaySessionOwner::new(owner));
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

    run_managed_setup_step(app, |app| {
        let (dispatcher, data_dispatcher) = acacia_script_cs::ffi::world_ptr::enter_world(&mut app.world, |scope| {
            activate_managed_play_generation(scope).map_err(|error| {
                acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(error.to_string())
            })?;
            if let Err(error) = host.initialize_gameplay_assembly(&engine_bridge_dll, &assembly) {
                return Err(managed_load_error(error));
            }
            host.resolve_dispatchers(&engine_bridge_dll)
        })
        .ok_or(acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1))??;
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);

        let setting_entries: Vec<acacia_app::SettingsEntry> =
            settings.iter().map(acacia_app::SettingsEntry::from).collect();
        app.world.insert_resource(SessionSettingsFiles(setting_entries.clone()));
        let settings_report = crate::finalize_runtime_project_settings(&mut app.world);
        if !settings_report.is_success() {
            return Err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(
                format!("failed to load settings: {}", settings_report.summary()),
            ));
        }

        cache_play_data(&mut app.world).map_err(|error| {
            acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(error.to_string())
        })?;
        let native_claims = crate::runtime_native_project_settings_claims(&app.world);
        acacia_script_cs::ffi::data_asset::pre_cache_settings_tables(&mut app.world, &setting_entries, &native_claims)
            .map_err(|error| {
                acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(error.to_string())
            })?;
        Ok(())
    })?;
    Ok(true)
}

/// Attach the C# scripts authored in `app`'s loaded world, in a Play session
/// [`load_managed_play`] started. `Awake` and `OnEnable` run here. A script whose
/// type the assembly lacks warns and stays pending.
///
/// A failure ends the managed session, as a failed load does.
#[cfg(not(target_arch = "wasm32"))]
pub fn attach_managed_play(app: &mut App) -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError> {
    validate_managed_play_owner(&app.world, "attach managed play scripts")
        .map_err(|error| acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(error.to_string()))?;
    run_managed_setup_step(app, |app| {
        let attach = attach_pending_managed_scripts_report(&mut app.world);
        if let Some(failure) = attach.failure() {
            return Err(acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(
                failure,
            ));
        }
        report_changed_diagnostic(&mut app.world, attach.waiting_diagnostic());
        acacia_script_cs::reconcile_managed_lifecycle_graph(app);
        Ok(())
    })
}

/// Run one step of the managed setup. A step that fails or panics takes the
/// whole session down and puts back the script fields it had consumed.
#[cfg(not(target_arch = "wasm32"))]
fn run_managed_setup_step(
    app: &mut App,
    step: impl FnOnce(&mut App) -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError>,
) -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError> {
    // The teardown drops the runtime's own claim on CoreCLR. This one keeps it
    // taken until the script fields are back.
    let _play_lease = app
        .world
        .get_resource::<ManagedCoreClrRuntimeResource>()
        .and_then(|runtime| runtime.play_lease.clone());
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&app.world);
    let result = catch_unwind(AssertUnwindSafe(|| step(app)));
    finish_initialized_managed_setup(result, || {
        cleanup_loaded_managed_play_setup(&mut app.world, &retry_snapshot)
    })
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
    session::hold_retry_snapshot(world, retry_snapshot);
    teardown_managed_play(world)
        .map(|_| ())
        .map_err(|error| error.to_string())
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
fn cache_play_data(world: &mut acacia_ecs::World) -> Result<(), acacia_script_cs::ffi::data_asset::DataPreCacheError> {
    if world.get_resource::<acacia_loader::AssetServer>().is_some() {
        acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(world, None)?;
    }
    Ok(())
}
