use acacia_app::App;

use crate::coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host};
use crate::pending_scripts::attach_pending_managed_scripts_report;

use super::coreclr::{
    coreclr_runtime_config_stem, first_coreclr_runtime_config, ManagedCoreClrRuntimeResource,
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

struct ManagedReloadIntent {
    entity: acacia_core::Entity,
    entity_bits: u64,
    script_type_id: u64,
    script_type_name: String,
}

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

    let host = shared_coreclr_host(&runtime_config)?;
    let engine_bridge_dll = shared_coreclr_engine_bridge_dll(&engine_dll)?;
    {
        let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
            &mut app.world as *mut acacia_ecs::World,
        ) else {
            return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
        };
        if let Err(err) = host.initialize_gameplay_assembly(&engine_bridge_dll, &assembly) {
            if let Ok(detail) = std::env::var("ACACIA_MANAGED_PLAY_LOAD_ERROR") {
                let detail = detail.trim();
                if !detail.is_empty() {
                    return Err(
                        acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
                            detail.to_string(),
                        ),
                    );
                }
            }
            return Err(err);
        }
    }
    let (dispatcher, data_dispatcher) = host.resolve_dispatchers(&engine_bridge_dll)?;
    let play_dispatcher = host.resolve_play_dispatcher(&engine_bridge_dll)?;
    app.world.insert_resource(dispatcher);
    app.world.insert_resource(data_dispatcher);
    app.world.insert_resource(play_dispatcher);
    app.world.insert_resource(ManagedCoreClrRuntimeResource {
        host,
        engine_dll: engine_bridge_dll,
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
    Ok(true)
}

pub fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<usize, String> {
    drain_managed_reference_handles(world)?;
    let detached = detach_all_managed_scripts(world)?;
    acacia_scripting::ffi::script::reset_script_packet_storage(world)?;
    let (host, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        (runtime.host, runtime.engine_dll.clone())
    };
    host.shutdown_gameplay_assembly(&engine_dll)
        .map_err(|err| format!("managed gameplay assembly shutdown failed: {err}"))?;
    Ok(detached)
}

pub fn reload_managed_play(
    world: &mut acacia_ecs::World,
) -> Result<ManagedPlayScriptReloadReport, String> {
    use acacia_scripting::hosting::reload::{ReloadCallbacks, ReloadMode};

    let (callbacks, mode, patch_requested_without_deltas, engine_dll) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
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

    let reload_intents = match stage_managed_scripts_for_reload(world) {
        Ok(intents) => intents,
        Err(err) => {
            clear_serialized_reload_snapshot(&callbacks);
            return Err(err);
        }
    };

    if let Err(err) = drain_managed_reference_handles(world) {
        clear_serialized_reload_snapshot(&callbacks);
        return Err(err);
    }

    let detached_scripts = match detach_managed_scripts_for_reload(world, &reload_intents) {
        Ok(count) => count,
        Err(err) => {
            clear_serialized_reload_snapshot(&callbacks);
            return Err(err);
        }
    };

    let complete = {
        let Some(_world_guard) =
            acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
        else {
            clear_serialized_reload_snapshot(&callbacks);
            return Err("failed to enter world pointer while completing script reload".to_string());
        };
        unsafe { (callbacks.complete_reload)() }
    };
    if complete != 0 {
        clear_serialized_reload_snapshot(&callbacks);
        return Err(format!("reload complete failed with code {complete}"));
    }

    {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "CoreCLR runtime was removed during script reload".to_string())?;
        let (dispatcher, data_dispatcher) = runtime
            .host
            .resolve_dispatchers(&engine_dll)
            .map_err(|err| format!("failed to re-resolve script dispatchers: {err}"))?;
        let play_dispatcher = runtime
            .host
            .resolve_play_dispatcher(&engine_dll)
            .map_err(|err| format!("failed to re-resolve play dispatcher: {err}"))?;
        world.insert_resource(dispatcher);
        world.insert_resource(data_dispatcher);
        world.insert_resource(play_dispatcher);
    }

    let attach = attach_pending_managed_scripts_report(world);
    if attach.failed > 0 {
        clear_serialized_reload_snapshot(&callbacks);
        return Err(format!(
            "script reload reattached {}/{} scripts; {} failed",
            attach.attached, attach.attempted, attach.failed
        ));
    }

    let deserialize = unsafe { (callbacks.deserialize_all)(serialized_ptr, serialized_len) };
    if deserialize != 0 {
        return Err(format!("reload deserialize failed with code {deserialize}"));
    }

    Ok(ManagedPlayScriptReloadReport {
        mode,
        patch_requested_without_deltas,
        detached_scripts,
        reattached_scripts: attach.attached,
    })
}

fn clear_serialized_reload_snapshot(
    callbacks: &acacia_scripting::hosting::reload::ReloadCallbacks,
) {
    unsafe {
        (callbacks.deserialize_all)(std::ptr::null(), 0);
    }
}

fn drain_managed_reference_handles(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while draining managed references".to_string());
    };
    let drained = acacia_scripting_core::script_teardown::drain_all_reference_handles(world)
        .map_err(|error| format!("failed to drain managed reference handles: {error}"))?;
    Ok(drained)
}

fn stage_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
) -> Result<Vec<ManagedReloadIntent>, String> {
    let script_components = {
        let Some(script_types) = world.get_resource::<acacia_scripting_core::ScriptTypeMap>()
        else {
            return Ok(Vec::new());
        };
        script_types
            .iter_script_components()
            .map(|(component_id, script_type_id)| {
                (
                    *component_id,
                    *script_type_id,
                    script_types.type_name(*script_type_id).map(str::to_owned),
                )
            })
            .collect::<Vec<_>>()
    };

    let mut intents = Vec::new();
    for (component_id, script_type_id, script_type_name) in script_components {
        let Some(script_type_name) = script_type_name else {
            return Err(format!(
                "registered script type {:#x} has no canonical name",
                script_type_id.0
            ));
        };
        let entities = world
            .iter_component_by_id(component_id)
            .filter_map(|(entity, pointer)| {
                let slot =
                    unsafe { &*(pointer as *const acacia_scripting_core::script_slot::ScriptSlot) };
                (slot.gc_handle != 0).then_some(entity)
            })
            .collect::<Vec<_>>();
        for entity in entities {
            let entity_bits = (entity.generation() as u64) << 32 | u64::from(entity.index());
            intents.push(ManagedReloadIntent {
                entity,
                entity_bits,
                script_type_id: script_type_id.0,
                script_type_name: script_type_name.clone(),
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

    if intents.is_empty() {
        return Ok(intents);
    }
    acacia_scripting_core::PendingScriptFields::register(world);
    for intent in &intents {
        if let Some(pending) =
            world.get_component_mut::<acacia_scripting_core::PendingScriptFields>(intent.entity)
        {
            pending.insert_existing_native(intent.script_type_name.clone());
        } else {
            let mut pending = acacia_scripting_core::PendingScriptFields::default();
            pending.insert_existing_native(intent.script_type_name.clone());
            world.add_component(intent.entity, pending);
        }
    }

    Ok(intents)
}

fn detach_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
    intents: &[ManagedReloadIntent],
) -> Result<usize, String> {
    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while detaching managed scripts".to_string());
    };

    for intent in intents {
        let status = unsafe {
            acacia_scripting::ffi::script::acacia_script_detach_for_reload_from_world(
                world as *mut acacia_ecs::World,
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
    }

    if let Some(exit) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.exit)
    {
        unsafe { exit() };
    }

    Ok(intents.len())
}

fn detach_all_managed_scripts(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let slots = {
        let Some(script_types) = world.get_resource::<acacia_scripting_core::ScriptTypeMap>()
        else {
            return Ok(0);
        };
        let pairs: Vec<_> = script_types.iter_script_components().copied().collect();
        let mut slots = Vec::new();
        for (component_id, script_type_id) in pairs {
            for (entity, _) in world.iter_component_by_id(component_id) {
                let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
                slots.push((entity_bits, script_type_id.0));
            }
        }
        slots
    };

    if slots.is_empty() {
        if let Some(exit) = world
            .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
            .and_then(|play| play.exit)
        {
            unsafe { exit() };
        }
        return Ok(0);
    }

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while detaching managed scripts".to_string());
    };

    for (entity_bits, script_type_id) in &slots {
        let status = acacia_scripting::ffi::script::acacia_script_detach(
            acacia_scripting::types::FfiEntity(*entity_bits),
            acacia_scripting::types::FfiScriptTypeId(*script_type_id),
        );
        if status != acacia_scripting::StatusCode::Ok {
            return Err(format!(
                "failed to detach managed script entity={entity_bits:#x} type={script_type_id:#x}: {status:?}"
            ));
        }
    }

    if let Some(exit) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.exit)
    {
        unsafe { exit() };
    }

    Ok(slots.len())
}

#[cfg(test)]
mod tests {
    use std::alloc::Layout;

    use acacia_core::ComponentTypeId;
    use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
    use acacia_scripting_core::script_slot::ScriptSlot;
    use acacia_scripting_core::{PendingScriptFieldOrigin, PendingScriptFields, ScriptTypeMap};

    use super::stage_managed_scripts_for_reload;

    #[test]
    fn reload_staging_is_empty_without_live_scripts() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(ScriptTypeMap::new());

        assert!(stage_managed_scripts_for_reload(&mut world)
            .expect("empty reload staging")
            .is_empty());
        assert_eq!(
            world
                .iter_component_by_id(ComponentTypeId::of::<PendingScriptFields>())
                .count(),
            0
        );
    }

    #[test]
    fn reload_staging_preserves_multiple_scripts_on_one_entity() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let mut script_types = ScriptTypeMap::new();
        for (type_id, name, handle) in [(2, "Game.Beta", 22), (1, "Game.Alpha", 11)] {
            let component_id = ComponentTypeId::next_dynamic();
            world.component_registry_mut().register_by_id(
                component_id,
                Layout::new::<ScriptSlot>(),
                None,
                Some(ScriptSlot::clone_into_ptr),
                "ScriptSlot",
            );
            let script_type_id = ScriptTypeId(type_id);
            script_types.register(
                script_type_id,
                name.to_string(),
                TEST_LAYOUT_FINGERPRINT,
                CallbackMask::NONE,
                component_id,
            );
            let slot = ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE);
            unsafe {
                let _ = world.add_component_by_id(
                    entity,
                    component_id,
                    (&slot as *const ScriptSlot).cast(),
                    std::mem::size_of::<ScriptSlot>(),
                );
            }
        }
        world.insert_resource(script_types);

        let intents = stage_managed_scripts_for_reload(&mut world).expect("reload staging");
        assert_eq!(
            intents
                .iter()
                .map(|intent| intent.script_type_name.as_str())
                .collect::<Vec<_>>(),
            ["Game.Alpha", "Game.Beta"]
        );
        let pending = world
            .get_component::<PendingScriptFields>(entity)
            .expect("pending reload intents");
        assert_eq!(pending.scripts.len(), 2);
        assert_eq!(
            pending.origin("Game.Alpha"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(
            pending.origin("Game.Beta"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
    }

    fn entity_bits(entity: acacia_core::Entity) -> u64 {
        (entity.generation() as u64) << 32 | u64::from(entity.index())
    }
}
