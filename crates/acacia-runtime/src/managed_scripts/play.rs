use acacia_app::App;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

mod cleanup;
mod detach;
mod reload;

pub use reload::{reload_managed_play, ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport};

use cleanup::{
    cleanup_failed_managed_play, cleanup_failed_managed_play_preserving_retry,
    drain_managed_reference_handles, finish_initialized_managed_setup,
    remove_managed_play_resources,
};
use detach::detach_all_managed_scripts;

use crate::coreclr_host::{
    claim_coreclr_play_session, shared_coreclr_engine_bridge_dll, shared_coreclr_host,
};
use crate::pending_scripts::attach_pending_managed_scripts_report;

use super::coreclr::{
    coreclr_runtime_config_stem, first_coreclr_runtime_config, ManagedCoreClrRuntimeResource,
};
use super::retry::ManagedScriptRetrySnapshot;

/// Load CoreCLR managed scripts from a built `scripts_dir` into `app` and attach
/// the loaded world's pending managed scripts, for driving a headless play
/// session outside the normal runtime boot path (e.g. the editor play backend).
///
/// Returns `Ok(true)` when a managed runtime was loaded, `Ok(false)` when the
/// directory has no `*.runtimeconfig.json` (no managed code to run), and `Err`
/// on a load failure. [`acacia_scripting::ScriptingPlugin`] must already be
/// added to `app` so the resolved dispatchers are wired into the scheduler, and
/// the world must already be loaded so pending script fields exist to attach.
///
/// The CoreCLR runtime is process-global: only one managed play session can be
/// initialized per process, and all calls must occur on the same thread.
pub fn setup_managed_play(
    app: &mut App,
    scripts_dir: &std::path::Path,
) -> Result<bool, acacia_scripting::hosting::runtime::ScriptingError> {
    let Some(runtime_config) = first_coreclr_runtime_config(scripts_dir) else {
        return Ok(false);
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        return Err(
            acacia_scripting::hosting::runtime::ScriptingError::AssemblyNotFound(
                runtime_config.display().to_string(),
            ),
        );
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    // Verify the managed assembly exists before initializing or reusing CoreCLR.
    // Returning `Ok(false)` keeps a missing/cleaned build retryable after the
    // caller runs Build Scripts.
    if !assembly.is_file() {
        return Ok(false);
    }
    if !engine_dll.is_file() {
        return Err(
            acacia_scripting::hosting::runtime::ScriptingError::AssemblyNotFound(
                engine_dll.display().to_string(),
            ),
        );
    }

    let play_lease = claim_coreclr_play_session()
        .map_err(acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed)?;
    if app
        .world
        .get_resource::<ManagedCoreClrRuntimeResource>()
        .is_some()
    {
        return Err(
            acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
                "a CoreCLR managed runtime is already loaded in this world".to_string(),
            ),
        );
    }

    let host = shared_coreclr_host(&runtime_config)?;
    let engine_bridge_dll = shared_coreclr_engine_bridge_dll(&engine_dll)?;
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&app.world);
    let initialize_result = {
        let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
            &mut app.world as *mut acacia_ecs::World,
        ) else {
            return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
        };
        host.initialize_gameplay_assembly(&engine_bridge_dll, &assembly)
    };
    if let Err(error) = initialize_result {
        let error = std::env::var("ACACIA_MANAGED_PLAY_LOAD_ERROR")
            .ok()
            .map(|detail| detail.trim().to_owned())
            .filter(|detail| !detail.is_empty())
            .map_or(error, |detail| {
                acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(detail)
            });
        return match cleanup_failed_managed_play_preserving_retry(
            &mut app.world,
            host,
            &engine_bridge_dll,
            &retry_snapshot,
        ) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(
                acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                    "{error}; managed play cleanup also failed: {cleanup_error}"
                )),
            ),
        };
    }
    let setup_lease = play_lease.clone();
    let setup_result = catch_unwind(AssertUnwindSafe(|| {
        let (dispatcher, data_dispatcher) = host.resolve_dispatchers(&engine_bridge_dll)?;
        let play_dispatcher = host.resolve_play_dispatcher(&engine_bridge_dll)?;
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);
        app.world.insert_resource(play_dispatcher);
        app.world.insert_resource(ManagedCoreClrRuntimeResource {
            host,
            engine_dll: engine_bridge_dll.clone(),
            play_lease: Some(play_lease),
        });

        let attach = attach_pending_managed_scripts_report(&mut app.world);
        if attach.failed > 0 {
            let detail = if attach.failed_details.is_empty() {
                attach.attempted_names.join(", ")
            } else {
                attach.failed_details.join("; ")
            };
            return Err(
                acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                    "failed to attach {}/{} authored managed script(s): {}",
                    attach.failed, attach.attempted, detail
                )),
            );
        }
        acacia_scripting::reconcile_managed_lifecycle_graph(app);
        Ok(())
    }));
    finish_initialized_managed_setup(setup_result, || {
        cleanup_failed_managed_play_preserving_retry(
            &mut app.world,
            host,
            &engine_bridge_dll,
            &retry_snapshot,
        )
    })?;
    drop(setup_lease);
    Ok(true)
}

pub fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let (host, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        runtime.validate_play_owner("tear down managed play")?;
        (runtime.host, runtime.engine_dll.clone())
    };
    let teardown = catch_unwind(AssertUnwindSafe(|| -> Result<usize, String> {
        drain_managed_reference_handles(world)?;
        detach_all_managed_scripts(world)
    }));
    match teardown {
        Ok(Ok(detached)) => {
            let shutdown = catch_unwind(AssertUnwindSafe(|| {
                host.shutdown_gameplay_assembly(&engine_dll)
            }));
            match shutdown {
                Ok(Ok(())) => {
                    remove_managed_play_resources(world);
                    Ok(detached)
                }
                Ok(Err(error)) => {
                    let error = format!("managed gameplay assembly shutdown failed: {error}");
                    match cleanup_failed_managed_play(world, host, &engine_dll) {
                        Ok(()) => Err(error),
                        Err(cleanup_error) => Err(format!(
                            "{error}; managed play cleanup also failed: {cleanup_error}"
                        )),
                    }
                }
                Err(payload) => {
                    if let Err(error) = cleanup_failed_managed_play(world, host, &engine_dll) {
                        tracing::error!(%error, "managed play cleanup failed after shutdown panic");
                    }
                    resume_unwind(payload)
                }
            }
        }
        Ok(Err(error)) => match cleanup_failed_managed_play(world, host, &engine_dll) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(format!(
                "{error}; managed play cleanup also failed: {cleanup_error}"
            )),
        },
        Err(payload) => {
            if let Err(error) = cleanup_failed_managed_play(world, host, &engine_dll) {
                tracing::error!(%error, "managed play cleanup failed after teardown panic");
            }
            resume_unwind(payload)
        }
    }
}

pub fn managed_play_is_loaded(world: &acacia_ecs::World) -> bool {
    world
        .get_resource::<ManagedCoreClrRuntimeResource>()
        .is_some()
}

pub fn abort_managed_play(world: &mut acacia_ecs::World) -> Result<bool, String> {
    let Some((host, engine_dll)) = world
        .get_resource::<ManagedCoreClrRuntimeResource>()
        .map(|runtime| {
            runtime
                .validate_play_owner("abort managed play")
                .map(|()| (runtime.host, runtime.engine_dll.clone()))
        })
        .transpose()?
    else {
        return Ok(false);
    };
    cleanup_failed_managed_play(world, host, &engine_dll)?;
    Ok(true)
}

#[cfg(test)]
mod tests;
