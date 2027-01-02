use acacia_core::engine::EntityBits;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_app::App;

use super::cleanup::{clear_serialized_reload_snapshot, finish_terminal_reload_stage};
use super::detach::{
    ManagedScriptTopology, detach_managed_script_topologies, drain_managed_reference_handles,
    preflight_live_managed_scripts,
};
use super::session::{
    BeginGenerationError, activate_managed_play_generation, begin_managed_play_shutdown, hold_retry_snapshot,
    invoke_managed_play_exit, reset_native_play_administrative_state, stop_native_play_services,
};
use super::{
    ManagedCoreClrRuntimeResource, ManagedPlayReloadError, ManagedPlayShutdownError, ManagedScriptDetachError,
    ManagedScriptRetrySnapshot, attach_pending_managed_scripts_report, teardown_managed_play,
};

use crate::pending_script_diagnostics::report_changed_diagnostic;
use crate::pending_scripts::entries::{PendingScriptRecordKey, consume_pending_script_records};
use acacia_script_fields::{PendingScriptFieldOrigin, PendingScriptFields};
use acacia_scripting_core::ScriptReloadMode;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedPlayScriptReloadReport {
    pub mode: ScriptReloadMode,
    pub patch_requested_without_deltas: bool,
    pub detached_scripts: usize,
    pub reattached_scripts: usize,
}

pub(super) struct ManagedReloadIntent {
    pub(super) entity: acacia_core::Entity,
    pub(super) entity_bits: u64,
    pub(super) script_type_id: u64,
    pub(super) attachment_identity: u64,
    pub(super) script_type_name: String,
    pub(super) enabled: bool,
}

impl ManagedReloadIntent {
    fn topology(&self) -> ManagedScriptTopology {
        ManagedScriptTopology::live(
            self.entity,
            self.entity_bits,
            acacia_scripting_core::ScriptTypeId::from_raw_unchecked(self.script_type_id),
            self.attachment_identity,
        )
    }
}

pub fn reload_managed_play(app: &mut App) -> Result<ManagedPlayScriptReloadReport, super::ManagedPlayError> {
    reload_managed_play_with(app, |_| {})
}

/// Reloads the live managed scripts of `app`, invoking `before_reattach` once
/// the old generation has exited and before the rebuilt scripts load and run
/// their startup callbacks. A reload refused before the old generation exits
/// leaves play as it was and never calls `before_reattach`.
pub fn reload_managed_play_with(
    app: &mut App,
    before_reattach: impl FnOnce(&mut acacia_ecs::World),
) -> Result<ManagedPlayScriptReloadReport, super::ManagedPlayError> {
    use acacia_script_cs::hosting::reload::ReloadCallbacks;
    use acacia_script_cs::hosting::runtime::ScriptingError;

    let mut before_reattach = Some(before_reattach);

    let world = &mut app.world;
    if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
        return Err(super::ManagedPlayError::PoisonedReload);
    }
    let (callbacks, mode, patch_requested_without_deltas, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or(super::ManagedPlayError::MissingCoreClrRuntime)?;
        runtime
            .validate_play_owner("reload managed play")
            .map_err(super::ManagedPlayError::InvalidPlayOwner)?;
        let callbacks = ReloadCallbacks::resolve(runtime.host.runtime(), &runtime.engine_dll)
            .map_err(super::ManagedPlayError::ResolveReloadCallbacks)?;
        let raw_mode = (callbacks.get_reload_mode)();
        let Some(reload_mode) = ScriptReloadMode::from_i32(raw_mode) else {
            return Err(super::ManagedPlayError::InvalidReloadMode { raw_mode });
        };
        let mode = ScriptReloadMode::Full;
        (
            callbacks,
            mode,
            reload_mode == ScriptReloadMode::Patch,
            runtime.engine_dll.clone(),
        )
    };

    let reload_intents = collect_managed_reload_intents(world)
        .map_err(ManagedPlayReloadError::from)
        .map_err(super::ManagedPlayError::ReloadStage)?;
    preflight_live_managed_scripts(world, reload_intents.iter().map(ManagedReloadIntent::topology), true)
        .map_err(ManagedPlayReloadError::from)
        .map_err(super::ManagedPlayError::ReloadStage)?;
    let retry_snapshot =
        capture_reload_retry_snapshot(world, &reload_intents).map_err(super::ManagedPlayError::ReloadStage)?;

    // The last step that leaves play as it is: from here on a failure ends it.
    let prepare = (callbacks.prepare_for_reload)();
    if prepare != 0 {
        return Err(super::ManagedPlayError::ReloadStage(
            ManagedPlayReloadError::PrepareFailed(super::managed_load_error(ScriptingError::LoadFailed(prepare))),
        ));
    }

    begin_reload_shutdown(world, || (callbacks.cancel_reload)()).map_err(super::ManagedPlayError::BeginShutdown)?;
    if let Err(error) = stop_native_play_services(world) {
        return Err(rollback_failed_managed_reload_preserving_retry(
            world,
            ManagedPlayReloadError::from(error),
            &retry_snapshot,
        ));
    }

    let mut serialized_ptr: *mut u8 = std::ptr::null_mut();
    let mut serialized_len: i32 = 0;
    // SAFETY: `serialize_all` is `ReloadBridge.SerializeAll(byte**, int*)`, resolved above from the
    // `&'static` host runtime. Its two out-parameters are exclusive borrows of the live
    // `serialized_ptr` (`*mut u8`) and `serialized_len` (`i32`) locals, which it only writes.
    let serialize = unsafe { (callbacks.serialize_all)(&mut serialized_ptr, &mut serialized_len) };
    if serialize != 0 {
        return Err(fail_managed_reload(
            world,
            &callbacks,
            &retry_snapshot,
            ManagedPlayReloadError::SerializeFailed { code: serialize },
        ));
    }

    let terminal_stage = catch_unwind(AssertUnwindSafe(|| -> Result<usize, ManagedPlayReloadError> {
        drain_managed_reference_handles(world)?;
        install_reload_pending_fields(world, &reload_intents);
        Ok(detach_managed_scripts_for_reload(world, &reload_intents)?)
    }));
    let detached_scripts = finish_terminal_reload_stage(
        terminal_stage,
        || clear_serialized_reload_snapshot(&callbacks),
        || cleanup_failed_managed_reload(world, &retry_snapshot),
        |error, cleanup| ManagedPlayReloadError::CleanupFailed {
            error: Box::new(error),
            cleanup: Box::new(cleanup),
        },
    )
    .map_err(super::ManagedPlayError::ReloadStage)?;

    let post_reload = catch_unwind(AssertUnwindSafe(
        || -> Result<ManagedPlayScriptReloadReport, ManagedPlayReloadError> {
            stop_native_play_services(world)?;
            acacia_script_cs::ffi::script::reset_script_packet_storage(world)
                .map_err(ManagedPlayShutdownError::ResetPacketStorage)?;
            reset_native_play_administrative_state(world)?;
            if let Some(mut store) = world.get_resource_mut::<acacia_scripting_core::data_store::DataAssetStore>() {
                store.reset_registrations();
            }
            evict_pending_project_settings_tables(world);
            invoke_managed_play_exit(world)?;
            if let Some(before_reattach) = before_reattach.take() {
                before_reattach(world);
            }

            let complete = acacia_script_cs::ffi::world_ptr::enter_world(world, |_| (callbacks.complete_reload)())
                .ok_or(ManagedPlayReloadError::CompleteWorldContextUnavailable)?;
            if complete != 0 {
                return Err(ManagedPlayReloadError::CompleteFailed(super::managed_load_error(
                    ScriptingError::LoadFailed(complete),
                )));
            }

            let (dispatcher, data_dispatcher, play_dispatcher, ffi_hooks) = {
                let runtime = world
                    .get_resource::<ManagedCoreClrRuntimeResource>()
                    .ok_or(ManagedPlayReloadError::RuntimeRemoved)?;
                runtime.validate_play_owner("complete managed play reload")?;
                let (dispatcher, data_dispatcher) = runtime
                    .host
                    .resolve_dispatchers(&engine_dll)
                    .map_err(ManagedPlayReloadError::ReResolveDispatchers)?;
                let play_dispatcher = runtime
                    .host
                    .resolve_play_dispatcher(&engine_dll)
                    .map_err(ManagedPlayReloadError::ReResolvePlayDispatcher)?;
                let ffi_hooks = runtime.host.resolve_ffi_metrics_hooks(&engine_dll).ok();
                (dispatcher, data_dispatcher, play_dispatcher, ffi_hooks)
            };
            world.insert_resource(dispatcher);
            world.insert_resource(data_dispatcher);
            world.insert_resource(play_dispatcher);
            if let Some(hooks) = ffi_hooks {
                world.insert_resource(hooks);
            }

            acacia_script_cs::ffi::world_ptr::enter_world(world, activate_managed_play_generation)
                .ok_or(ManagedPlayReloadError::ActivateWorldContextUnavailable)?
                .map_err(|error| match error {
                    BeginGenerationError::MissingAdminDispatcher => ManagedPlayReloadError::MissingAdminDispatcher,
                    BeginGenerationError::BeginGenerationFailed { code } => {
                        ManagedPlayReloadError::BeginGenerationFailed { code }
                    }
                })?;

            let settings_report = crate::finalize_runtime_project_settings(world);
            if !settings_report.is_success() {
                return Err(ManagedPlayReloadError::ProjectSettings(settings_report.summary()));
            }
            super::cache_play_data(world).map_err(ManagedPlayReloadError::CachePlayData)?;
            if let Some(settings) = world
                .get_resource::<super::SessionSettingsFiles>()
                .map(|files| files.0.clone())
            {
                let native_claims = crate::runtime_native_project_settings_claims(world);
                acacia_script_cs::ffi::data_asset::pre_cache_settings_tables(world, &settings, &native_claims)
                    .map_err(ManagedPlayReloadError::CachePlayData)?;
            }
            let attach = attach_pending_managed_scripts_report(world);
            if attach.failed > 0 {
                return Err(ManagedPlayReloadError::ReattachFailed {
                    attached: attach.attached,
                    attempted: attach.attempted,
                    failed: attach.failed,
                });
            }
            report_changed_diagnostic(world, attach.waiting_diagnostic());

            let deserialize =
                // SAFETY: `serialized_ptr` and `serialized_len` are what `SerializeAll` wrote
                // above: either null and 0, which `DeserializeAll` returns on without reading, or
                // the start and exact length of the byte array `ReloadBridge` keeps pinned through
                // its static `GCHandle` in the engine assembly, which `CompleteReload` does not
                // unload. Only `SerializeAll`, `DeserializeAll` and `ShutdownGameplayAssembly` free
                // that handle; none ran since, and every failure path above clears the snapshot and
                // returns before reaching this call.
                unsafe { (callbacks.deserialize_all)(serialized_ptr, serialized_len) };
            if deserialize != 0 {
                return Err(ManagedPlayReloadError::DeserializeFailed { code: deserialize });
            }

            Ok(ManagedPlayScriptReloadReport {
                mode,
                patch_requested_without_deltas,
                detached_scripts,
                reattached_scripts: attach.attached,
            })
        },
    ));

    let report = match post_reload {
        Ok(Ok(report)) => report,
        Ok(Err(error)) => {
            return Err(fail_managed_reload(world, &callbacks, &retry_snapshot, error));
        }
        Err(payload) => {
            clear_serialized_reload_snapshot(&callbacks);
            if let Err(error) = cleanup_failed_managed_reload(world, &retry_snapshot) {
                tracing::error!(%error, "managed play cleanup failed after reload panic");
            }
            resume_unwind(payload)
        }
    };

    let reconcile = catch_unwind(AssertUnwindSafe(|| {
        acacia_script_cs::reconcile_managed_lifecycle_graph(app);
    }));
    if let Err(payload) = reconcile {
        clear_serialized_reload_snapshot(&callbacks);
        if let Err(error) = cleanup_failed_managed_reload(&mut app.world, &retry_snapshot) {
            tracing::error!(%error, "managed play cleanup failed after graph reconcile panic");
        }
        resume_unwind(payload);
    }
    Ok(report)
}

pub(super) fn begin_reload_shutdown(
    world: &mut acacia_ecs::World,
    cancel_reload: impl FnOnce() -> i32,
) -> Result<(), ManagedPlayShutdownError> {
    let Err(error) = begin_managed_play_shutdown(world) else {
        return Ok(());
    };
    if !matches!(error, ManagedPlayShutdownError::Owner(_)) {
        let status = cancel_reload();
        if status == 0 {
            acacia_scripting_core::dispatch::allow_managed_play_service_starts();
        } else {
            tracing::error!(code = status, "failed to reopen managed services after refused reload");
        }
    }
    Err(error)
}

pub(super) fn capture_reload_retry_snapshot(
    world: &acacia_ecs::World,
    intents: &[ManagedReloadIntent],
) -> Result<ManagedScriptRetrySnapshot, ManagedPlayReloadError> {
    let live = intents
        .iter()
        .map(|intent| (intent.entity, intent.script_type_name.as_str(), intent.enabled));
    ManagedScriptRetrySnapshot::capture_for_reload(world, live).map_err(|error| {
        ManagedPlayReloadError::ReadFieldsFailed {
            script: error.script,
            message: error.message,
        }
    })
}

fn evict_pending_project_settings_tables(world: &mut acacia_ecs::World) {
    let keys: Vec<String> = world
        .get_resource::<acacia_app::PendingProjectSettings>()
        .map(|pending| pending.entries().iter().map(|entry| entry.key.clone()).collect())
        .unwrap_or_default();
    if keys.is_empty() {
        return;
    }
    if let Some(mut tables) = world.get_resource_mut::<acacia_app::ProjectSettingsTables>() {
        for key in keys {
            tables.remove(acacia_core::AssetId::from_stable_name(&acacia_app::settings_asset_id(
                &key,
            )));
        }
    }
}

fn fail_managed_reload(
    world: &mut acacia_ecs::World,
    callbacks: &acacia_script_cs::hosting::reload::ReloadCallbacks,
    retry_snapshot: &ManagedScriptRetrySnapshot,
    error: ManagedPlayReloadError,
) -> super::ManagedPlayError {
    clear_serialized_reload_snapshot(callbacks);
    rollback_failed_managed_reload_preserving_retry(world, error, retry_snapshot)
}

pub(super) fn rollback_failed_managed_reload_preserving_retry(
    world: &mut acacia_ecs::World,
    error: ManagedPlayReloadError,
    retry_snapshot: &ManagedScriptRetrySnapshot,
) -> super::ManagedPlayError {
    match cleanup_failed_managed_reload(world, retry_snapshot) {
        Ok(()) => super::ManagedPlayError::ReloadStage(error),
        Err(cleanup_error) => super::ManagedPlayError::ReloadRollbackFailed {
            error: Box::new(error),
            rollback: Box::new(cleanup_error),
        },
    }
}

fn cleanup_failed_managed_reload(
    world: &mut acacia_ecs::World,
    retry_snapshot: &ManagedScriptRetrySnapshot,
) -> Result<(), super::ManagedPlayError> {
    acacia_scripting_core::dispatch::block_managed_play_service_starts();
    hold_retry_snapshot(world, retry_snapshot);
    let teardown = teardown_managed_play(world).map(|_| ());
    if let Err(error) = remove_reload_records_of_live_scripts(world) {
        tracing::error!(%error, "could not list the scripts a failed reload left live");
    }
    teardown
}

/// Takes back what [`install_reload_pending_fields`] recorded for scripts that
/// are live after all: their detach failed and so did the teardown after it.
/// The attach pass fails on a record of a script that is live.
fn remove_reload_records_of_live_scripts(world: &mut acacia_ecs::World) -> Result<(), ManagedScriptDetachError> {
    let records: Vec<_> = collect_managed_reload_intents(world)?
        .into_iter()
        .filter(|live| {
            world
                .get_component::<PendingScriptFields>(live.entity)
                .and_then(|pending| pending.origin(&live.script_type_name))
                == Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        })
        .map(|live| PendingScriptRecordKey {
            entity_bits: live.entity_bits,
            script_name: live.script_type_name,
        })
        .collect();
    consume_pending_script_records(world, &records);
    Ok(())
}

pub(super) fn collect_managed_reload_intents(
    world: &acacia_ecs::World,
) -> Result<Vec<ManagedReloadIntent>, ManagedScriptDetachError> {
    let script_names = {
        let Some(script_types) = world.get_resource::<acacia_scripting_core::ScriptTypeMap>() else {
            let has_live_scripts = world
                .get_resource::<acacia_scripting_core::ManagedScriptStore>()
                .is_some_and(|store| store.iter().any(|(_, _, entry)| entry.slot().gc_handle != 0));
            if has_live_scripts {
                return Err(ManagedScriptDetachError::MissingScriptTypeRegistry);
            }
            return Ok(Vec::new());
        };
        let mut names = std::collections::HashMap::with_capacity(script_types.len());
        for script_type_id in script_types.iter_script_types() {
            let Some(name) = script_types.type_name(*script_type_id) else {
                return Err(ManagedScriptDetachError::MissingScriptTypeName {
                    script_type_id: script_type_id.value(),
                });
            };
            names.insert(*script_type_id, name.to_owned());
        }
        names
    };

    let mut intents = Vec::new();
    if let Some(store) = world.get_resource::<acacia_scripting_core::ManagedScriptStore>() {
        for (entity, script_type_id, entry) in store.iter() {
            if entry.slot().gc_handle == 0 {
                continue;
            }
            let Some(script_type_name) = script_names.get(&script_type_id) else {
                return Err(ManagedScriptDetachError::UnregisteredScriptType {
                    script_type_id: script_type_id.value(),
                });
            };
            let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
            intents.push(ManagedReloadIntent {
                entity,
                entity_bits,
                script_type_id: script_type_id.value(),
                attachment_identity: entry.attachment_identity(),
                script_type_name: script_type_name.clone(),
                enabled: acacia_scripting_core::managed_component::is_enabled(world, entity, script_type_id),
            });
        }
    }
    intents.sort_unstable_by(|left, right| {
        left.entity_bits.cmp(&right.entity_bits).then_with(|| {
            left.script_type_name
                .cmp(&right.script_type_name)
                .then_with(|| left.script_type_id.cmp(&right.script_type_id))
        })
    });
    Ok(intents)
}

pub(super) fn install_reload_pending_fields(world: &mut acacia_ecs::World, intents: &[ManagedReloadIntent]) {
    if intents.is_empty() {
        return;
    }
    PendingScriptFields::register(world);
    for intent in intents {
        if let Some(mut pending) = world.get_component_mut::<PendingScriptFields>(intent.entity) {
            pending.insert_existing_native(intent.script_type_name.clone());
            pending.set_enabled(&intent.script_type_name, intent.enabled);
        } else {
            let mut pending = PendingScriptFields::default();
            pending.insert_existing_native(intent.script_type_name.clone());
            pending.set_enabled(&intent.script_type_name, intent.enabled);
            world.add_component(intent.entity, pending);
        }
    }
}

#[cfg(test)]
pub(super) fn stage_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
) -> Result<Vec<ManagedReloadIntent>, ManagedScriptDetachError> {
    let intents = collect_managed_reload_intents(world)?;
    install_reload_pending_fields(world, &intents);
    Ok(intents)
}

pub(super) fn detach_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
    intents: &[ManagedReloadIntent],
) -> Result<usize, ManagedScriptDetachError> {
    let topologies = intents.iter().map(ManagedReloadIntent::topology).collect::<Vec<_>>();
    detach_managed_script_topologies(world, &topologies)
}
