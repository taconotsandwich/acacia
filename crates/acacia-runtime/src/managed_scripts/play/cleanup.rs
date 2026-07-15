use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::detach::detach_all_managed_scripts;

pub(super) struct ManagedPlayExitGuard {
    world: *mut acacia_ecs::World,
    cleanup: ManagedPlayExitCleanup,
    exit: Option<acacia_scripting::dispatch::ManagedPlayExitFn>,
    finished: bool,
}

pub(super) enum ManagedPlayExitCleanup {
    PreserveInitialStorage(acacia_scripting_core::ManagedScriptStore),
    RemoveAllStorage,
}

impl ManagedPlayExitCleanup {
    pub(super) fn preserve_initial_storage(world: &acacia_ecs::World) -> Self {
        let snapshot = world
            .get_resource::<acacia_scripting_core::ManagedScriptStore>()
            .cloned()
            .unwrap_or_default();
        Self::PreserveInitialStorage(snapshot)
    }
}

impl ManagedPlayExitGuard {
    pub(super) fn new(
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

    pub(super) fn finish(mut self) -> Result<(), String> {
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

pub(super) fn run_detach_attempts<T>(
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

pub(super) fn finish_initialized_managed_setup<T>(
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

pub(super) fn finish_terminal_reload_stage<T>(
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

pub(super) fn cleanup_failed_managed_play_preserving_retry(
    world: &mut acacia_ecs::World,
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: &std::path::Path,
    retry_snapshot: &super::ManagedScriptRetrySnapshot,
) -> Result<(), String> {
    let cleanup = cleanup_failed_managed_play(world, host, engine_dll);
    retry_snapshot.restore(world);
    cleanup
}

pub(super) fn cleanup_failed_managed_play(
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

pub(super) fn remove_managed_play_resources(world: &mut acacia_ecs::World) {
    if let Some(script_types) = world.get_resource_mut::<acacia_scripting_core::ScriptTypeMap>() {
        script_types.abort_registration_set();
    }
    if let Some(lifecycle) =
        world.get_resource_mut::<acacia_scripting_core::ManagedLifecycleRegistry>()
    {
        lifecycle.abort_registration_set();
    }
    world.insert_resource(acacia_scripting::ScriptDispatcher::new());
    world.remove_resource::<acacia_scripting::data_dispatch::DataDispatcher>();
    world.remove_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>();
    world.remove_resource::<super::ManagedCoreClrRuntimeResource>();
}

pub(super) fn clear_serialized_reload_snapshot(
    callbacks: &acacia_scripting::hosting::reload::ReloadCallbacks,
) {
    unsafe {
        (callbacks.deserialize_all)(std::ptr::null(), 0);
    }
}

pub(super) fn drain_managed_reference_handles(
    world: &mut acacia_ecs::World,
) -> Result<usize, String> {
    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while draining managed references".to_string());
    };
    let drained = acacia_scripting_core::script_teardown::drain_all_reference_handles(world)
        .map_err(|error| format!("failed to drain managed reference handles: {error}"))?;
    Ok(drained)
}

pub(super) fn managed_play_exit(
    world: &acacia_ecs::World,
) -> Option<acacia_scripting::dispatch::ManagedPlayExitFn> {
    world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.exit)
}
