use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use acacia_app::App;

use super::cleanup::{
    cleanup_failed_managed_play_preserving_retry, clear_serialized_reload_snapshot,
    drain_managed_reference_handles, finish_terminal_reload_stage, managed_play_exit,
    run_detach_attempts, ManagedPlayExitCleanup,
};
use super::detach::preflight_live_managed_scripts;
use super::{
    attach_pending_managed_scripts_report, ManagedCoreClrRuntimeResource,
    ManagedScriptRetrySnapshot,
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
    pub(super) script_type_name: String,
    pub(super) enabled: bool,
}

pub fn reload_managed_play(app: &mut App) -> Result<ManagedPlayScriptReloadReport, String> {
    use acacia_scripting::hosting::reload::{ReloadCallbacks, ReloadMode};

    let world = &mut app.world;
    let (callbacks, mode, patch_requested_without_deltas, host, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        runtime.validate_play_owner("reload managed play")?;
        let callbacks = ReloadCallbacks::resolve(runtime.host.runtime(), &runtime.engine_dll)
            .map_err(|err| format!("failed to resolve script reload callbacks: {err}"))?;
        let raw_mode = unsafe { (callbacks.get_reload_mode)() };
        let reload_mode = match raw_mode {
            0 => ReloadMode::Patch,
            1 => ReloadMode::Full,
            other => {
                return Err(format!(
                    "managed reload mode returned invalid value {other}"
                ))
            }
        };
        let mode = match reload_mode {
            ReloadMode::Patch => ManagedPlayScriptReloadMode::Full,
            ReloadMode::Full => ManagedPlayScriptReloadMode::Full,
        };
        (
            callbacks,
            mode,
            reload_mode == ReloadMode::Patch,
            runtime.host,
            runtime.engine_dll.clone(),
        )
    };

    let mut serialized_ptr: *mut u8 = std::ptr::null_mut();
    let mut serialized_len: i32 = 0;
    let prepare = unsafe { (callbacks.prepare_for_reload)() };
    if prepare != 0 {
        return Err(format!("reload prepare failed with code {prepare}"));
    }
    let serialize = unsafe { (callbacks.serialize_all)(&mut serialized_ptr, &mut serialized_len) };
    if serialize != 0 {
        return Err(format!("reload serialize failed with code {serialize}"));
    }

    let reload_intents = match collect_managed_reload_intents(world) {
        Ok(intents) => intents,
        Err(err) => {
            clear_serialized_reload_snapshot(&callbacks);
            return Err(err);
        }
    };

    if let Err(err) = preflight_live_managed_scripts(
        world,
        reload_intents.iter().map(|intent| {
            (
                intent.entity,
                intent.entity_bits,
                acacia_scripting_core::ScriptTypeId(intent.script_type_id),
            )
        }),
        true,
    ) {
        clear_serialized_reload_snapshot(&callbacks);
        return Err(err);
    }

    let mut retry_snapshot = ManagedScriptRetrySnapshot::capture(world);
    for intent in &reload_intents {
        retry_snapshot.stage_existing_native(
            intent.entity,
            intent.script_type_name.clone(),
            intent.enabled,
        );
    }

    let terminal_stage = catch_unwind(AssertUnwindSafe(|| {
        drain_managed_reference_handles(world)?;
        install_reload_pending_fields(world, &reload_intents);
        detach_managed_scripts_for_reload(world, &reload_intents)
    }));
    let detached_scripts = finish_terminal_reload_stage(
        terminal_stage,
        || clear_serialized_reload_snapshot(&callbacks),
        || cleanup_failed_managed_play_preserving_retry(world, host, &engine_dll, &retry_snapshot),
    )?;

    let post_reload = catch_unwind(AssertUnwindSafe(
        || -> Result<ManagedPlayScriptReloadReport, String> {
            let complete = {
                let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
                    world as *mut acacia_ecs::World,
                ) else {
                    return Err(
                        "failed to enter world pointer while completing script reload".to_string(),
                    );
                };
                unsafe { (callbacks.complete_reload)() }
            };
            if complete != 0 {
                return Err(format!("reload complete failed with code {complete}"));
            }

            let (dispatcher, data_dispatcher) = host
                .resolve_dispatchers(&engine_dll)
                .map_err(|err| format!("failed to re-resolve script dispatchers: {err}"))?;
            let play_dispatcher = host
                .resolve_play_dispatcher(&engine_dll)
                .map_err(|err| format!("failed to re-resolve play dispatcher: {err}"))?;
            world.insert_resource(dispatcher);
            world.insert_resource(data_dispatcher);
            world.insert_resource(play_dispatcher);

            let attach = attach_pending_managed_scripts_report(world);
            if attach.failed > 0 {
                return Err(format!(
                    "script reload reattached {}/{} scripts; {} failed",
                    attach.attached, attach.attempted, attach.failed
                ));
            }

            let deserialize =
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

    let reload_result = match post_reload {
        Ok(Ok(report)) => Ok(report),
        Ok(Err(error)) => {
            clear_serialized_reload_snapshot(&callbacks);
            match cleanup_failed_managed_play_preserving_retry(
                world,
                host,
                &engine_dll,
                &retry_snapshot,
            ) {
                Ok(()) => Err(error),
                Err(cleanup_error) => Err(format!(
                    "{error}; managed play cleanup also failed: {cleanup_error}"
                )),
            }
        }
        Err(payload) => {
            clear_serialized_reload_snapshot(&callbacks);
            if let Err(error) = cleanup_failed_managed_play_preserving_retry(
                world,
                host,
                &engine_dll,
                &retry_snapshot,
            ) {
                tracing::error!(%error, "managed play cleanup failed after reload panic");
            }
            resume_unwind(payload)
        }
    };

    let report = reload_result?;
    let reconcile = catch_unwind(AssertUnwindSafe(|| {
        acacia_scripting::reconcile_managed_lifecycle_graph(app);
    }));
    if let Err(payload) = reconcile {
        clear_serialized_reload_snapshot(&callbacks);
        if let Err(error) = cleanup_failed_managed_play_preserving_retry(
            &mut app.world,
            host,
            &engine_dll,
            &retry_snapshot,
        ) {
            tracing::error!(%error, "managed play cleanup failed after graph reconcile panic");
        }
        resume_unwind(payload);
    }
    Ok(report)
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
            let entity_bits = (entity.generation() as u64) << 32 | u64::from(entity.index());
            intents.push(ManagedReloadIntent {
                entity,
                entity_bits,
                script_type_id: script_type_id.0,
                script_type_name: script_type_name.clone(),
                enabled: entry.slot().is_enabled(),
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
    preflight_live_managed_scripts(
        world,
        intents.iter().map(|intent| {
            (
                intent.entity,
                intent.entity_bits,
                acacia_scripting_core::ScriptTypeId(intent.script_type_id),
            )
        }),
        true,
    )?;
    let exit = managed_play_exit(world);
    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while detaching managed scripts".to_string());
    };
    let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(world);

    run_detach_attempts(world as *mut _, cleanup, intents, exit, |world, intent| {
        let status = unsafe {
            acacia_scripting::ffi::script::acacia_script_detach_for_reload_from_world(
                world,
                acacia_scripting::types::FfiEntity(intent.entity_bits),
                acacia_scripting::types::FfiScriptTypeId(intent.script_type_id),
            )
        };
        if status != acacia_scripting::StatusCode::Ok {
            return Err(format!(
                "failed to detach managed script entity={:#x} type={:#x}: {status:?}",
                intent.entity_bits, intent.script_type_id
            ));
        }
        Ok(())
    })
}
