use acacia_app::App;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::coreclr_host::{
    claim_coreclr_play_session, shared_coreclr_engine_bridge_dll, shared_coreclr_host,
};
use crate::pending_scripts::attach_pending_managed_scripts_report;

use super::coreclr::{
    coreclr_runtime_config_stem, first_coreclr_runtime_config, ManagedCoreClrRuntimeResource,
};
use super::retry::ManagedScriptRetrySnapshot;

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
    enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ManagedDetachIntent {
    entity: acacia_core::Entity,
    entity_bits: u64,
    script_type_id: acacia_scripting_core::ScriptTypeId,
    is_live: bool,
}

struct ManagedPlayExitGuard {
    world: *mut acacia_ecs::World,
    cleanup: ManagedPlayExitCleanup,
    exit: Option<acacia_scripting::dispatch::ManagedPlayExitFn>,
    finished: bool,
}

enum ManagedPlayExitCleanup {
    PreserveInitialStorage(acacia_scripting_core::ManagedScriptStore),
    RemoveAllStorage,
}

impl ManagedPlayExitCleanup {
    fn preserve_initial_storage(world: &acacia_ecs::World) -> Self {
        let snapshot = world
            .get_resource::<acacia_scripting_core::ManagedScriptStore>()
            .cloned()
            .unwrap_or_default();
        Self::PreserveInitialStorage(snapshot)
    }
}

impl ManagedPlayExitGuard {
    fn new(
        world: *mut acacia_ecs::World,
        cleanup: ManagedPlayExitCleanup,
        exit: Option<acacia_scripting::dispatch::ManagedPlayExitFn>,
    ) -> Self {
        Self {
            world,
            cleanup,
            exit,
            finished: false,
        }
    }

    fn finish(mut self) -> Result<(), String> {
        self.finish_cleanup(true)
    }

    fn finish_cleanup(&mut self, resume_cleanup_panic: bool) -> Result<(), String> {
        if std::mem::replace(&mut self.finished, true) {
            return Ok(());
        }

        let world = unsafe { &mut *self.world };
        let mut first_error = None;
        let mut first_panic = None;

        match catch_unwind(AssertUnwindSafe(|| {
            acacia_scripting_core::script_teardown::drain_all_reference_handles(world)
        })) {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                first_error = Some(format!(
                    "failed to drain reference handles created during script teardown: {error}"
                ));
            }
            Err(payload) => first_panic = Some(payload),
        }

        match catch_unwind(AssertUnwindSafe(|| {
            acacia_scripting::ffi::script::reset_script_packet_storage(world)
        })) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                first_error.get_or_insert_with(|| {
                    format!("failed to reset script packet state on play exit: {error}")
                });
            }
            Err(payload) => {
                if first_panic.is_none() {
                    first_panic = Some(payload);
                } else {
                    tracing::error!("additional panic while resetting script packet state");
                }
            }
        }

        let storage_cleanup = catch_unwind(AssertUnwindSafe(|| {
            if let ManagedPlayExitCleanup::PreserveInitialStorage(snapshot) = &mut self.cleanup {
                let dead_entities = snapshot
                    .iter()
                    .map(|(entity, _, _)| entity)
                    .filter(|entity| !world.is_alive(*entity))
                    .collect::<std::collections::HashSet<_>>();
                for entity in dead_entities {
                    snapshot.remove_entity(entity);
                }
            }
            if let Some(store) =
                world.get_resource_mut::<acacia_scripting_core::ManagedScriptStore>()
            {
                match &self.cleanup {
                    ManagedPlayExitCleanup::PreserveInitialStorage(snapshot) => {
                        store.reconcile_reload_snapshot(snapshot);
                    }
                    ManagedPlayExitCleanup::RemoveAllStorage => {
                        let keys = store
                            .iter()
                            .map(|(entity, script_type_id, _)| (entity, script_type_id))
                            .collect::<Vec<_>>();
                        for (entity, script_type_id) in keys {
                            store.remove(entity, script_type_id);
                        }
                    }
                }
            }
            world.remove_resource::<acacia_scripting::systems::ScriptDispatchIndex>();
        }));
        if let Err(payload) = storage_cleanup {
            if first_panic.is_none() {
                first_panic = Some(payload);
            } else {
                tracing::error!("additional panic while cleaning managed script storage");
            }
        }

        if let Some(exit) = self.exit.take() {
            unsafe { exit() };
        }

        if let Some(payload) = first_panic {
            if resume_cleanup_panic {
                resume_unwind(payload);
            }
            tracing::error!("panic suppressed during managed play cleanup while unwinding");
        }

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for ManagedPlayExitGuard {
    fn drop(&mut self) {
        if let Err(error) = self.finish_cleanup(false) {
            tracing::error!(%error, "managed play cleanup failed while unwinding");
        }
    }
}

fn run_detach_attempts<T>(
    world: *mut acacia_ecs::World,
    cleanup: ManagedPlayExitCleanup,
    intents: &[T],
    exit: Option<acacia_scripting::dispatch::ManagedPlayExitFn>,
    mut detach: impl FnMut(*mut acacia_ecs::World, &T) -> Result<(), String>,
) -> Result<usize, String> {
    let exit_guard = ManagedPlayExitGuard::new(world, cleanup, exit);
    let mut detached = 0;
    let mut first_error = None;
    for intent in intents {
        match detach(world, intent) {
            Ok(()) => detached += 1,
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    let cleanup_result = exit_guard.finish();
    match (first_error, cleanup_result) {
        (None, Ok(())) => Ok(detached),
        (Some(error), Ok(())) | (None, Err(error)) => Err(error),
        (Some(error), Err(cleanup_error)) => Err(format!(
            "{error}; managed play cleanup also failed: {cleanup_error}"
        )),
    }
}

fn finish_initialized_managed_setup<T>(
    setup: std::thread::Result<Result<T, acacia_scripting::hosting::runtime::ScriptingError>>,
    cleanup: impl FnOnce() -> Result<(), String>,
) -> Result<T, acacia_scripting::hosting::runtime::ScriptingError> {
    match setup {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => match cleanup() {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(
                acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                    "{error}; managed play cleanup also failed: {cleanup_error}"
                )),
            ),
        },
        Err(payload) => {
            if let Err(error) = cleanup() {
                tracing::error!(%error, "managed play cleanup failed after setup panic");
            }
            resume_unwind(payload)
        }
    }
}

fn finish_terminal_reload_stage<T>(
    stage: std::thread::Result<Result<T, String>>,
    clear_snapshot: impl FnOnce(),
    cleanup: impl FnOnce() -> Result<(), String>,
) -> Result<T, String> {
    match stage {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            clear_snapshot();
            match cleanup() {
                Ok(()) => Err(error),
                Err(cleanup_error) => Err(format!(
                    "{error}; managed play cleanup also failed: {cleanup_error}"
                )),
            }
        }
        Err(payload) => {
            clear_snapshot();
            if let Err(error) = cleanup() {
                tracing::error!(%error, "managed play cleanup failed after reload terminal-stage panic");
            }
            resume_unwind(payload)
        }
    }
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

pub fn reload_managed_play(
    world: &mut acacia_ecs::World,
) -> Result<ManagedPlayScriptReloadReport, String> {
    use acacia_scripting::hosting::reload::{ReloadCallbacks, ReloadMode};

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

    match post_reload {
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
    }
}

fn cleanup_failed_managed_play_preserving_retry(
    world: &mut acacia_ecs::World,
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: &std::path::Path,
    retry_snapshot: &ManagedScriptRetrySnapshot,
) -> Result<(), String> {
    let cleanup = cleanup_failed_managed_play(world, host, engine_dll);
    retry_snapshot.restore(world);
    cleanup
}

fn cleanup_failed_managed_play(
    world: &mut acacia_ecs::World,
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: &std::path::Path,
) -> Result<(), String> {
    let mut errors = Vec::new();

    match catch_unwind(AssertUnwindSafe(|| detach_all_managed_scripts(world))) {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => errors.push(format!("failed to detach managed scripts: {error}")),
        Err(_) => errors.push("panic while detaching managed scripts".to_string()),
    }

    let fallback_exit = managed_play_exit(world);
    match catch_unwind(AssertUnwindSafe(|| {
        ManagedPlayExitGuard::new(
            world as *mut _,
            ManagedPlayExitCleanup::RemoveAllStorage,
            fallback_exit,
        )
        .finish()
    })) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => errors.push(error),
        Err(_) => errors.push("panic during fallback managed play cleanup".to_string()),
    }

    match catch_unwind(AssertUnwindSafe(|| {
        host.shutdown_gameplay_assembly(engine_dll)
    })) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => errors.push(format!(
            "managed gameplay assembly shutdown failed: {error}"
        )),
        Err(_) => errors.push("panic while shutting down managed gameplay assembly".to_string()),
    }

    remove_managed_play_resources(world);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn remove_managed_play_resources(world: &mut acacia_ecs::World) {
    if let Some(script_types) = world.get_resource_mut::<acacia_scripting_core::ScriptTypeMap>() {
        script_types.abort_registration_set();
    }
    world.insert_resource(acacia_scripting::ScriptDispatcher::new());
    world.remove_resource::<acacia_scripting::data_dispatch::DataDispatcher>();
    world.remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
    world.remove_resource::<ManagedCoreClrRuntimeResource>();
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

fn managed_entity_bits(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

fn managed_play_exit(
    world: &acacia_ecs::World,
) -> Option<acacia_scripting::dispatch::ManagedPlayExitFn> {
    world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.exit)
}

fn collect_managed_detach_intents(world: &acacia_ecs::World) -> Option<Vec<ManagedDetachIntent>> {
    let store = world.get_resource::<acacia_scripting_core::ManagedScriptStore>()?;
    let script_types = world.get_resource::<acacia_scripting_core::ScriptTypeMap>();
    let mut intents = store
        .iter()
        .map(|(entity, script_type_id, entry)| ManagedDetachIntent {
            entity,
            entity_bits: managed_entity_bits(entity),
            script_type_id,
            is_live: entry.slot().gc_handle != 0,
        })
        .collect::<Vec<_>>();
    intents.sort_by_key(|intent| {
        match script_types.and_then(|script_types| {
            script_types.dispatch_registration_index(intent.script_type_id)
        }) {
            Some(index) => (false, u64::from(index), 0),
            None => (true, 0, intent.script_type_id.0),
        }
    });
    Some(intents)
}

fn preflight_live_managed_scripts(
    world: &acacia_ecs::World,
    scripts: impl IntoIterator<
        Item = (
            acacia_core::Entity,
            u64,
            acacia_scripting_core::ScriptTypeId,
        ),
    >,
    require_registered: bool,
) -> Result<(), String> {
    let store = world.get_resource::<acacia_scripting_core::ManagedScriptStore>();
    let script_types = world.get_resource::<acacia_scripting_core::ScriptTypeMap>();
    let mut seen = std::collections::HashSet::new();
    for (entity, entity_bits, script_type_id) in scripts {
        if !seen.insert((entity, script_type_id)) {
            return Err(format!(
                "duplicate managed script detach entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if entity_bits != managed_entity_bits(entity) {
            return Err(format!(
                "managed script detach entity identity changed for entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if !world.is_alive(entity) {
            return Err(format!(
                "managed script detach entity is dead entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if require_registered {
            let script_types = script_types
                .ok_or_else(|| "no managed script type registry is loaded".to_string())?;
            if !script_types.is_registered(script_type_id) {
                return Err(format!(
                    "live managed script type {:#x} is not registered",
                    script_type_id.0
                ));
            }
        }
        let entry = store
            .and_then(|store| store.get(entity, script_type_id))
            .ok_or_else(|| {
                format!(
                    "managed script disappeared before detach entity={entity_bits:#x} type={:#x}",
                    script_type_id.0
                )
            })?;
        if entry.slot().gc_handle == 0 {
            return Err(format!(
                "managed script is no longer live before detach entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if entry.slot().entity_bits != entity_bits {
            return Err(format!(
                "managed script slot entity mismatch before detach entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
    }
    Ok(())
}

fn collect_managed_reload_intents(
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

fn install_reload_pending_fields(world: &mut acacia_ecs::World, intents: &[ManagedReloadIntent]) {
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
fn stage_managed_scripts_for_reload(
    world: &mut acacia_ecs::World,
) -> Result<Vec<ManagedReloadIntent>, String> {
    let intents = collect_managed_reload_intents(world)?;
    install_reload_pending_fields(world, &intents);
    Ok(intents)
}

fn detach_managed_scripts_for_reload(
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

fn detach_all_managed_scripts(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let Some(scripts) = collect_managed_detach_intents(world) else {
        return Ok(0);
    };

    if scripts.is_empty() {
        ManagedPlayExitGuard::new(
            world as *mut _,
            ManagedPlayExitCleanup::RemoveAllStorage,
            managed_play_exit(world),
        )
        .finish()?;
        return Ok(0);
    }

    preflight_live_managed_scripts(
        world,
        scripts
            .iter()
            .filter(|intent| intent.is_live)
            .map(|intent| (intent.entity, intent.entity_bits, intent.script_type_id)),
        false,
    )?;
    let exit = managed_play_exit(world);
    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while detaching managed scripts".to_string());
    };

    run_detach_attempts(
        world as *mut _,
        ManagedPlayExitCleanup::RemoveAllStorage,
        &scripts,
        exit,
        |world, intent| {
            if !intent.is_live {
                let removed = unsafe { &mut *world }
                    .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
                    .remove(intent.entity, intent.script_type_id);
                if removed.is_none() {
                    return Err(format!(
                    "managed script placeholder disappeared before cleanup entity={:#x} type={:#x}",
                    intent.entity_bits, intent.script_type_id.0
                ));
                }
                return Ok(());
            }
            let status = acacia_scripting::ffi::script::acacia_script_detach(
                acacia_scripting::types::FfiEntity(intent.entity_bits),
                acacia_scripting::types::FfiScriptTypeId(intent.script_type_id.0),
            );
            if status != acacia_scripting::StatusCode::Ok {
                return Err(format!(
                    "failed to detach managed script entity={:#x} type={:#x}: {status:?}",
                    intent.entity_bits, intent.script_type_id.0
                ));
            }
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use acacia_core::ComponentTypeId;
    use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
    use acacia_scripting_core::script_slot::ScriptSlot;
    use acacia_scripting_core::{
        ManagedScriptEntry, ManagedScriptStore, PendingScriptFieldOrigin, PendingScriptFields,
        ScriptTypeMap,
    };

    use super::{
        collect_managed_detach_intents, collect_managed_reload_intents, detach_all_managed_scripts,
        detach_managed_scripts_for_reload, finish_initialized_managed_setup,
        finish_terminal_reload_stage, install_reload_pending_fields, run_detach_attempts,
        stage_managed_scripts_for_reload, ManagedPlayExitCleanup, ManagedReloadIntent,
    };

    thread_local! {
        static EXIT_CALLS: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        0
    }

    unsafe extern "C" fn fake_exit() {
        EXIT_CALLS.with(|calls| calls.set(calls.get() + 1));
    }

    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    fn reset_exit_calls() {
        EXIT_CALLS.with(|calls| calls.set(0));
    }

    fn exit_calls() -> usize {
        EXIT_CALLS.with(Cell::get)
    }

    fn install_exit_dispatcher(world: &mut acacia_ecs::World) {
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: Some(fake_exit),
            free: fake_free,
            apply_project_renderer: None,
        });
    }

    #[test]
    fn initialized_setup_panic_runs_cleanup_before_resuming() {
        let cleaned = Cell::new(false);
        let setup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
                panic!("setup panic")
            },
        ));

        let resumed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finish_initialized_managed_setup(setup, || {
                cleaned.set(true);
                Ok(())
            })
        }));

        assert!(resumed.is_err());
        assert!(cleaned.get());
    }

    #[test]
    fn reload_reference_drain_panic_runs_terminal_cleanup_before_resuming() {
        let snapshot_cleared = Cell::new(false);
        let cleaned = Cell::new(false);
        let stage =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
                panic!("reference retirement dispatch panic")
            }));

        let resumed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finish_terminal_reload_stage(
                stage,
                || snapshot_cleared.set(true),
                || {
                    cleaned.set(true);
                    Ok(())
                },
            )
        }));

        assert!(resumed.is_err());
        assert!(snapshot_cleared.get());
        assert!(cleaned.get());
    }

    #[test]
    fn reload_staging_is_empty_without_live_scripts() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(ManagedScriptStore::new());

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
    fn reload_staging_rejects_live_storage_without_type_registry() {
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type_id = ScriptTypeId(77);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(store);

        let error = match stage_managed_scripts_for_reload(&mut world) {
            Ok(_) => panic!("live storage without a type registry must reject reload staging"),
            Err(error) => error,
        };

        assert_eq!(error, "no managed script type registry is loaded");
        assert!(world.get_component::<PendingScriptFields>(entity).is_none());
        assert_eq!(
            world
                .resource::<ManagedScriptStore>()
                .get(entity, script_type_id)
                .unwrap()
                .slot()
                .gc_handle,
            11
        );
    }

    #[test]
    fn reload_intent_collection_is_read_only_until_staging_is_committed() {
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type_id = ScriptTypeId(1);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "Game.Script".to_string(),
            0x889b_f4eb_3dbf_c7f3,
            CallbackMask::NONE,
        );
        let mut store = ManagedScriptStore::new();
        let mut slot = ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE);
        slot.enabled = 0;
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(script_types);
        world.insert_resource(store);

        let intents = collect_managed_reload_intents(&world).expect("reload intent collection");
        assert_eq!(intents.len(), 1);
        assert!(!intents[0].enabled);
        assert!(world.get_component::<PendingScriptFields>(entity).is_none());

        install_reload_pending_fields(&mut world, &intents);
        let pending = world
            .get_component::<PendingScriptFields>(entity)
            .expect("reload pending fields");
        assert!(pending.scripts.contains_key("Game.Script"));
        assert_eq!(pending.is_enabled("Game.Script"), Some(false));
    }

    #[test]
    fn reload_staging_rejects_live_unregistered_storage() {
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type_id = ScriptTypeId(77);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(store);

        let error = match stage_managed_scripts_for_reload(&mut world) {
            Ok(_) => panic!("live unregistered storage must reject reload staging"),
            Err(error) => error,
        };
        assert!(error.contains("is not registered"));
        assert!(world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type_id));
    }

    #[test]
    fn reload_staging_preserves_multiple_scripts_on_one_entity() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let mut script_types = ScriptTypeMap::new();
        let mut store = ManagedScriptStore::new();
        for (type_id, name, handle) in [(2, "Game.Beta", 22), (1, "Game.Alpha", 11)] {
            let script_type_id = ScriptTypeId(type_id);
            script_types.register(
                script_type_id,
                name.to_string(),
                TEST_LAYOUT_FINGERPRINT,
                CallbackMask::NONE,
            );
            let slot = ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE);
            store
                .insert(
                    entity,
                    script_type_id,
                    ManagedScriptEntry::new(slot, Vec::new()),
                    0,
                )
                .unwrap();
        }
        world.insert_resource(script_types);
        world.insert_resource(store);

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

    #[test]
    fn reload_staging_orders_entities_then_canonical_script_names() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        let mut world = acacia_ecs::World::new();
        let first_entity = world.spawn();
        let second_entity = world.spawn();
        let alpha = ScriptTypeId(1);
        let beta = ScriptTypeId(2);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            beta,
            "Game.Beta".to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        script_types.register(
            alpha,
            "Game.Alpha".to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        let mut store = ManagedScriptStore::new();
        for (entity, script_type_id, handle) in [
            (second_entity, beta, 22),
            (first_entity, beta, 12),
            (second_entity, alpha, 21),
            (first_entity, alpha, 11),
        ] {
            store
                .insert(
                    entity,
                    script_type_id,
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE),
                        Vec::new(),
                    ),
                    0,
                )
                .unwrap();
        }
        world.insert_resource(script_types);
        world.insert_resource(store);

        let intents = stage_managed_scripts_for_reload(&mut world).expect("reload staging");
        assert_eq!(
            intents
                .iter()
                .map(|intent| (intent.entity, intent.script_type_name.as_str()))
                .collect::<Vec<_>>(),
            [
                (first_entity, "Game.Alpha"),
                (first_entity, "Game.Beta"),
                (second_entity, "Game.Alpha"),
                (second_entity, "Game.Beta"),
            ]
        );
    }

    #[test]
    fn detach_all_intents_keep_registration_type_order() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        let mut world = acacia_ecs::World::new();
        let first_entity = world.spawn();
        let second_entity = world.spawn();
        let first_registered = ScriptTypeId(20);
        let second_registered = ScriptTypeId(10);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            first_registered,
            "Game.First".to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        script_types.register(
            second_registered,
            "Game.Second".to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        let mut store = ManagedScriptStore::new();
        for (entity, script_type_id, handle) in [
            (first_entity, second_registered, 11),
            (second_entity, first_registered, 22),
            (first_entity, first_registered, 12),
        ] {
            store
                .insert(
                    entity,
                    script_type_id,
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE),
                        Vec::new(),
                    ),
                    0,
                )
                .unwrap();
        }
        world.insert_resource(script_types);
        world.insert_resource(store);

        let intents = collect_managed_detach_intents(&world).expect("managed detach intents");
        assert_eq!(
            intents
                .iter()
                .map(|intent| (intent.script_type_id, intent.entity))
                .collect::<Vec<_>>(),
            [
                (first_registered, second_entity),
                (first_registered, first_entity),
                (second_registered, first_entity),
            ]
        );
    }

    #[test]
    fn reload_detach_preflight_rejects_stale_intent_before_mutation() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let attached = ScriptTypeId(1);
        let missing = ScriptTypeId(2);
        let mut script_types = ScriptTypeMap::new();
        for (script_type_id, name) in [(attached, "Game.Attached"), (missing, "Game.Missing")] {
            script_types.register(
                script_type_id,
                name.to_string(),
                TEST_LAYOUT_FINGERPRINT,
                CallbackMask::NONE,
            );
        }
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                attached,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(script_types);
        world.insert_resource(store);
        install_exit_dispatcher(&mut world);
        let intents = [
            ManagedReloadIntent {
                entity,
                entity_bits: entity_bits(entity),
                script_type_id: attached.0,
                script_type_name: "Game.Attached".to_string(),
                enabled: true,
            },
            ManagedReloadIntent {
                entity,
                entity_bits: entity_bits(entity),
                script_type_id: missing.0,
                script_type_name: "Game.Missing".to_string(),
                enabled: true,
            },
        ];

        let error = detach_managed_scripts_for_reload(&mut world, &intents)
            .expect_err("stale reload intent must fail preflight");
        assert!(error.contains("disappeared before detach"));
        assert_eq!(
            world
                .resource::<ManagedScriptStore>()
                .get(entity, attached)
                .unwrap()
                .slot()
                .gc_handle,
            11
        );
        assert_eq!(exit_calls(), 0);
    }

    #[test]
    fn detach_all_releases_unregistered_live_entries_and_placeholders() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let placeholder_entity = world.spawn();
        let live_entity = world.spawn();
        let placeholder_type = ScriptTypeId(1);
        let unregistered_live_type = ScriptTypeId(2);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            placeholder_type,
            "Game.Placeholder".to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                placeholder_entity,
                placeholder_type,
                ManagedScriptEntry::new(
                    ScriptSlot::new(
                        GCHandle(0),
                        entity_bits(placeholder_entity),
                        CallbackMask::NONE,
                    ),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        store
            .insert(
                live_entity,
                unregistered_live_type,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(22), entity_bits(live_entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(script_types);
        world.insert_resource(store);
        install_exit_dispatcher(&mut world);

        let detached = detach_all_managed_scripts(&mut world)
            .expect("unregistered live storage uses its stored callback mask");
        assert_eq!(detached, 2);
        let store = world.resource::<ManagedScriptStore>();
        assert!(!store.contains(placeholder_entity, placeholder_type));
        assert!(!store.contains(live_entity, unregistered_live_type));
        assert_eq!(exit_calls(), 1);
    }

    #[test]
    fn detach_attempts_exit_once_after_later_failure() {
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
        let initial_epoch = world
            .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
            .get();
        let mut attempted = Vec::new();

        let error = run_detach_attempts(
            &mut world as *mut _,
            ManagedPlayExitCleanup::RemoveAllStorage,
            &[1, 2, 3],
            Some(fake_exit),
            |_, intent| {
                attempted.push(*intent);
                if *intent == 2 {
                    return Err("packet owner cleanup failed".to_string());
                }
                Ok(())
            },
        )
        .expect_err("later detach failure must propagate");

        assert_eq!(error, "packet owner cleanup failed");
        assert_eq!(attempted, [1, 2, 3]);
        assert_ne!(
            world
                .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
                .get(),
            initial_epoch
        );
        assert_eq!(exit_calls(), 1);
    }

    #[test]
    fn failed_reload_exit_neutralizes_initial_handles_and_removes_new_attachments() {
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let live_entity = world.spawn();
        let placeholder_entity = world.spawn();
        let added_entity = world.spawn();
        let live_type = ScriptTypeId(1);
        let placeholder_type = ScriptTypeId(2);
        let added_type = ScriptTypeId(3);
        let mut store = ManagedScriptStore::new();
        for (entity, script_type_id, handle) in [
            (live_entity, live_type, 11),
            (placeholder_entity, placeholder_type, 0),
        ] {
            store
                .insert(
                    entity,
                    script_type_id,
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE),
                        Vec::new(),
                    ),
                    0,
                )
                .unwrap();
        }
        world.insert_resource(store);
        world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
        let initial_epoch = world
            .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
            .get();
        let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(&world);
        let world_ptr = &mut world as *mut acacia_ecs::World;

        let error = run_detach_attempts(
            world_ptr,
            cleanup,
            &[1, 2],
            Some(fake_exit),
            |world, attempt| {
                if *attempt == 1 {
                    unsafe { &mut *world }
                        .resource_mut::<ManagedScriptStore>()
                        .insert(
                            added_entity,
                            added_type,
                            ManagedScriptEntry::new(
                                ScriptSlot::new(
                                    GCHandle(33),
                                    entity_bits(added_entity),
                                    CallbackMask::NONE,
                                ),
                                Vec::new(),
                            ),
                            0,
                        )
                        .unwrap();
                    return Ok(());
                }
                Err("late detach failure".to_string())
            },
        )
        .expect_err("late reload detach failure must propagate");

        assert_eq!(error, "late detach failure");
        let store = world.resource::<ManagedScriptStore>();
        assert_eq!(
            store.get(live_entity, live_type).unwrap().slot().gc_handle,
            0
        );
        assert!(store.contains(placeholder_entity, placeholder_type));
        assert!(!store.contains(added_entity, added_type));
        assert_ne!(
            world
                .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
                .get(),
            initial_epoch
        );
        assert_eq!(exit_calls(), 1);
    }

    #[test]
    fn failed_reload_exit_restores_original_after_same_key_replacement() {
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type_id = ScriptTypeId(1);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                    vec![7],
                ),
                1,
            )
            .unwrap();
        world.insert_resource(store);
        let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(&world);
        let world_ptr = &mut world as *mut acacia_ecs::World;

        let error = run_detach_attempts(world_ptr, cleanup, &[1], Some(fake_exit), |world, _| {
            let store = unsafe { &mut *world }.resource_mut::<ManagedScriptStore>();
            store.remove(entity, script_type_id).unwrap();
            store
                .insert(
                    entity,
                    script_type_id,
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(22), entity_bits(entity), CallbackMask::NONE),
                        vec![9],
                    ),
                    1,
                )
                .unwrap();
            Err("replacement callback failed".to_string())
        })
        .expect_err("same-key replacement failure must propagate");

        assert_eq!(error, "replacement callback failed");
        let original = world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type_id)
            .unwrap();
        assert_eq!(original.slot().gc_handle, 0);
        assert_eq!(original.fixed_fields(), &[7]);
        assert_eq!(exit_calls(), 1);
    }

    #[test]
    fn failed_reload_exit_does_not_restore_storage_for_despawned_entity() {
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type_id = ScriptTypeId(1);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(store);
        let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(&world);
        let world_ptr = &mut world as *mut acacia_ecs::World;

        let error = run_detach_attempts(world_ptr, cleanup, &[1], Some(fake_exit), |world, _| {
            assert!(unsafe { &mut *world }.despawn(entity));
            Err("despawn callback failed".to_string())
        })
        .expect_err("despawn callback failure must propagate");

        assert_eq!(error, "despawn callback failed");
        assert!(!world.is_alive(entity));
        assert!(!world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type_id));
        assert_eq!(exit_calls(), 1);
    }

    #[test]
    fn detach_panic_cleans_native_storage_before_managed_exit() {
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type_id = ScriptTypeId(1);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(store);
        let world_ptr = &mut world as *mut acacia_ecs::World;

        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = run_detach_attempts(
                world_ptr,
                ManagedPlayExitCleanup::RemoveAllStorage,
                &[1],
                Some(fake_exit),
                |_, _| panic!("managed detach panic"),
            );
        }));

        assert!(panic.is_err());
        assert!(world.resource::<ManagedScriptStore>().is_empty());
        assert_eq!(exit_calls(), 1);
    }

    #[test]
    fn detach_all_cleans_failed_reload_placeholders_and_live_scripts() {
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        reset_exit_calls();
        let mut world = acacia_ecs::World::new();
        let live_entity = world.spawn();
        let neutralized_entity = world.spawn();
        let live_type_id = ScriptTypeId(1);
        let removed_type_id = ScriptTypeId(2);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            live_type_id,
            "Game.Live".to_string(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                live_entity,
                live_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(11), entity_bits(live_entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        store
            .insert(
                neutralized_entity,
                removed_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(
                        GCHandle(0),
                        entity_bits(neutralized_entity),
                        CallbackMask::NONE,
                    ),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(script_types);
        world.insert_resource(store);
        install_exit_dispatcher(&mut world);

        assert_eq!(
            detach_all_managed_scripts(&mut world).expect("detach all after failed reload"),
            2
        );
        assert!(world.resource::<ManagedScriptStore>().is_empty());
        assert_eq!(exit_calls(), 1);
    }

    fn entity_bits(entity: acacia_core::Entity) -> u64 {
        (entity.generation() as u64) << 32 | u64::from(entity.index())
    }
}
