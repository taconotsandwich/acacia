use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_app::App;

use super::cleanup::{clear_serialized_reload_snapshot, finish_terminal_reload_stage};
use super::detach::{
    ManagedScriptTopology, detach_managed_script_topologies, drain_managed_reference_handles,
    preflight_live_managed_scripts,
};
use super::session::{
    activate_managed_play_generation, begin_managed_play_shutdown, invoke_managed_play_exit,
    reset_native_play_administrative_state, stop_native_play_services,
};
use super::{
    ManagedCoreClrRuntimeResource, ManagedScriptRetrySnapshot,
    attach_pending_managed_scripts_report, teardown_managed_play,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedPlayScriptReloadMode {
    Patch,
    Full,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedPlayScriptReloadReport {
    pub mode: ManagedPlayScriptReloadMode,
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
            acacia_scripting_core::ScriptTypeId(self.script_type_id),
            self.attachment_identity,
        )
    }
}

pub fn reload_managed_play(app: &mut App) -> Result<ManagedPlayScriptReloadReport, String> {
    use acacia_script_cs::hosting::reload::{ReloadCallbacks, ReloadMode};

    let world = &mut app.world;
    if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
        return Err("poisoned managed play session cannot reload; tear it down first".to_string());
    }
    let (callbacks, mode, patch_requested_without_deltas, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        runtime.validate_play_owner("reload managed play")?;
        let callbacks = ReloadCallbacks::resolve(runtime.host.runtime(), &runtime.engine_dll)
            .map_err(|error| format!("failed to resolve script reload callbacks: {error}"))?;
        // SAFETY: `get_reload_mode` is `ReloadBridge.GetReloadMode`, which
        // `ReloadCallbacks::resolve` just resolved as its exact argument-free `() -> int` signature
        // from the runtime of the `&'static` CoreCLR host; that runtime is never unloaded and the
        // call passes no pointers.
        let raw_mode = unsafe { (callbacks.get_reload_mode)() };
        let reload_mode = match raw_mode {
            0 => ReloadMode::Patch,
            1 => ReloadMode::Full,
            other => {
                return Err(format!(
                    "managed reload mode returned invalid value {other}"
                ));
            }
        };
        let mode = match reload_mode {
            ReloadMode::Patch | ReloadMode::Full => ManagedPlayScriptReloadMode::Full,
        };
        (
            callbacks,
            mode,
            reload_mode == ReloadMode::Patch,
            runtime.engine_dll.clone(),
        )
    };

    let reload_intents = collect_managed_reload_intents(world)?;
    preflight_live_managed_scripts(
        world,
        reload_intents.iter().map(ManagedReloadIntent::topology),
        true,
    )?;
    let mut retry_snapshot = ManagedScriptRetrySnapshot::capture(world);
    for intent in &reload_intents {
        retry_snapshot.stage_existing_native(
            intent.entity,
            intent.script_type_name.clone(),
            intent.enabled,
        );
    }

    begin_managed_play_shutdown(world)?;
    if let Err(error) = stop_native_play_services(world) {
        return Err(rollback_failed_managed_reload_preserving_retry(
            world,
            error,
            &retry_snapshot,
        ));
    }

    let mut serialized_ptr: *mut u8 = std::ptr::null_mut();
    let mut serialized_len: i32 = 0;
    // SAFETY: `prepare_for_reload` is the argument-free `ReloadBridge.PrepareForReload` entry
    // resolved at the top of this function from the never-unloaded `&'static` host runtime; it
    // receives no pointers.
    let prepare = unsafe { (callbacks.prepare_for_reload)() };
    if prepare != 0 {
        return Err(fail_managed_reload(
            world,
            &callbacks,
            &retry_snapshot,
            format!("reload prepare failed with code {prepare}"),
        ));
    }
    // SAFETY: `serialize_all` is `ReloadBridge.SerializeAll(byte**, int*)`, resolved above from the
    // `&'static` host runtime. Its two out-parameters are exclusive borrows of the live
    // `serialized_ptr` (`*mut u8`) and `serialized_len` (`i32`) locals, which it only writes.
    let serialize = unsafe { (callbacks.serialize_all)(&mut serialized_ptr, &mut serialized_len) };
    if serialize != 0 {
        return Err(fail_managed_reload(
            world,
            &callbacks,
            &retry_snapshot,
            format!("reload serialize failed with code {serialize}"),
        ));
    }

    let terminal_stage = catch_unwind(AssertUnwindSafe(|| {
        drain_managed_reference_handles(world)?;
        install_reload_pending_fields(world, &reload_intents);
        detach_managed_scripts_for_reload(world, &reload_intents)
    }));
    let detached_scripts = finish_terminal_reload_stage(
        terminal_stage,
        || clear_serialized_reload_snapshot(&callbacks),
        || cleanup_failed_managed_reload(world, &retry_snapshot),
    )?;

    let post_reload = catch_unwind(AssertUnwindSafe(
        || -> Result<ManagedPlayScriptReloadReport, String> {
            stop_native_play_services(world)?;
            acacia_script_cs::ffi::script::reset_script_packet_storage(world)?;
            reset_native_play_administrative_state()?;
            invoke_managed_play_exit(world)?;

            let complete = acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
                // SAFETY: `complete_reload` is the argument-free reload entry
                // point the managed runtime resolved, and the world it may
                // re-enter is bound with no host borrow live.
                unsafe { (callbacks.complete_reload)() }
            })
            .ok_or_else(|| {
                "failed to enter world pointer while completing script reload".to_string()
            })?;
            if complete != 0 {
                return Err(format!("reload complete failed with code {complete}"));
            }

            let (dispatcher, data_dispatcher, play_dispatcher) = {
                let runtime = world
                    .get_resource::<ManagedCoreClrRuntimeResource>()
                    .ok_or_else(|| {
                        "CoreCLR runtime was removed during script reload".to_string()
                    })?;
                runtime.validate_play_owner("complete managed play reload")?;
                let (dispatcher, data_dispatcher) = runtime
                    .host
                    .resolve_dispatchers(&engine_dll)
                    .map_err(|error| {
                    format!("failed to re-resolve script dispatchers: {error}")
                })?;
                let play_dispatcher = runtime
                    .host
                    .resolve_play_dispatcher(&engine_dll)
                    .map_err(|error| format!("failed to re-resolve play dispatcher: {error}"))?;
                (dispatcher, data_dispatcher, play_dispatcher)
            };
            world.insert_resource(dispatcher);
            world.insert_resource(data_dispatcher);
            world.insert_resource(play_dispatcher);

            acacia_script_cs::ffi::world_ptr::enter_world(world, activate_managed_play_generation)
                .ok_or_else(|| {
                    "failed to enter world pointer while activating script reload".to_string()
                })??;

            super::cache_play_data(world)?;
            let attach = attach_pending_managed_scripts_report(world);
            if attach.failed > 0 {
                return Err(format!(
                    "script reload reattached {}/{} scripts; {} failed",
                    attach.attached, attach.attempted, attach.failed
                ));
            }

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
                return Err(format!("reload deserialize failed with code {deserialize}"));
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
            return Err(fail_managed_reload(
                world,
                &callbacks,
                &retry_snapshot,
                error,
            ));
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

fn fail_managed_reload(
    world: &mut acacia_ecs::World,
    callbacks: &acacia_script_cs::hosting::reload::ReloadCallbacks,
    retry_snapshot: &ManagedScriptRetrySnapshot,
    error: impl std::fmt::Display,
) -> String {
    clear_serialized_reload_snapshot(callbacks);
    rollback_failed_managed_reload_preserving_retry(world, error, retry_snapshot)
}

fn rollback_failed_managed_reload_preserving_retry(
    world: &mut acacia_ecs::World,
    error: impl std::fmt::Display,
    retry_snapshot: &ManagedScriptRetrySnapshot,
) -> String {
    match cleanup_failed_managed_reload(world, retry_snapshot) {
        Ok(()) => error.to_string(),
        Err(cleanup_error) => format!("{error}; managed reload rollback failed: {cleanup_error}"),
    }
}

fn cleanup_failed_managed_reload(
    world: &mut acacia_ecs::World,
    retry_snapshot: &ManagedScriptRetrySnapshot,
) -> Result<(), String> {
    acacia_scripting_core::dispatch::block_managed_play_service_starts();
    let cleanup = teardown_managed_play(world).map(|_| ());
    retry_snapshot.restore(world);
    cleanup
}

pub(super) fn collect_managed_reload_intents(
    world: &acacia_ecs::World,
) -> Result<Vec<ManagedReloadIntent>, String> {
    let script_names = {
        let Some(script_types) = world.get_resource::<acacia_scripting_core::ScriptTypeMap>()
        else {
            let has_live_scripts = world
                .get_resource::<acacia_scripting_core::ManagedScriptStore>()
                .is_some_and(|store| {
                    store
                        .iter()
                        .any(|(_, _, entry)| entry.slot().gc_handle != 0)
                });
            if has_live_scripts {
                return Err("no managed script type registry is loaded".to_string());
            }
            return Ok(Vec::new());
        };
        let mut names = std::collections::HashMap::with_capacity(script_types.len());
        for script_type_id in script_types.iter_script_types() {
            let Some(name) = script_types.type_name(*script_type_id) else {
                return Err(format!(
                    "registered script type {:#x} has no canonical name",
                    script_type_id.0
                ));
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
                return Err(format!(
                    "live managed script type {:#x} is not registered",
                    script_type_id.0
                ));
            };
            let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
            intents.push(ManagedReloadIntent {
                entity,
                entity_bits,
                script_type_id: script_type_id.0,
                attachment_identity: entry.attachment_identity(),
                script_type_name: script_type_name.clone(),
                enabled: acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity,
                    script_type_id,
                ),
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

pub(super) fn install_reload_pending_fields(
    world: &mut acacia_ecs::World,
    intents: &[ManagedReloadIntent],
) {
    if intents.is_empty() {
        return;
    }
    acacia_scripting_core::PendingScriptFields::register(world);
    for intent in intents {
        if let Some(pending) =
            world.get_component_mut::<acacia_scripting_core::PendingScriptFields>(intent.entity)
        {
            pending.insert_existing_native(intent.script_type_name.clone());
            pending.set_enabled(&intent.script_type_name, intent.enabled);
        } else {
            let mut pending = acacia_scripting_core::PendingScriptFields::default();
            pending.insert_existing_native(intent.script_type_name.clone());
            pending.set_enabled(&intent.script_type_name, intent.enabled);
            world.add_component(intent.entity, pending);
        }
    }
}

#[cfg(test)]
pub(super) fn stage_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
) -> Result<Vec<ManagedReloadIntent>, String> {
    let intents = collect_managed_reload_intents(world)?;
    install_reload_pending_fields(world, &intents);
    Ok(intents)
}

pub(super) fn detach_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
    intents: &[ManagedReloadIntent],
) -> Result<usize, String> {
    let topologies = intents
        .iter()
        .map(ManagedReloadIntent::topology)
        .collect::<Vec<_>>();
    detach_managed_script_topologies(world, &topologies)
}
