#[cfg(not(target_arch = "wasm32"))]
use acacia_app::App;

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod coreclr;
#[cfg(not(target_arch = "wasm32"))]
mod native_plugins;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod nativeaot;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native_plugins::{load_native_plugins, register_static_native_plugins};
#[cfg(feature = "scripting")]
mod play;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
mod retry;
#[cfg(all(test, feature = "scripting"))]
pub(crate) mod test_support;
#[cfg(feature = "scripting")]
pub use play::teardown_managed_play;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use play::{
    abort_managed_play, managed_play_is_loaded, reload_managed_play, setup_managed_play,
    ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport,
};
#[cfg(feature = "scripting")]
#[allow(unused_imports)]
pub(crate) use play::{
    activate_managed_play_generation, begin_managed_play_session,
    cancel_managed_play_session_start, register_packaged_managed_play_shutdown,
    ManagedPlaySessionOwner, ManagedWebRuntimeResource,
};

#[cfg(feature = "scripting")]
pub(crate) fn run_registered_script_dispatch_scope(
    world: &mut acacia_ecs::World,
    operation: impl FnOnce(&mut acacia_ecs::World),
) -> Result<(), &'static str> {
    let Some(scope) = world
        .get_resource::<acacia_script_cs::dispatch::ScriptDispatchScope>()
        .copied()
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
    drop(callback);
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
    assert!(
        completed,
        "ScriptDispatchScope swallowed a managed user mutation panic"
    );
    assert!(
        accepted,
        "ScriptDispatchScope rejected an applied managed user mutation"
    );
    Ok(())
}

/// No-op managed-script loader for scripting-stripped runtimes: with the C#
/// host compiled out there is nothing to host, so boot simply skips it.
#[cfg(all(not(target_arch = "wasm32"), not(feature = "scripting")))]
pub(crate) fn load_managed_scripts(
    _app: &mut App,
    _data_dir: &std::path::Path,
) -> Result<(), String> {
    Ok(())
}

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub(crate) fn load_managed_scripts(
    app: &mut App,
    data_dir: &std::path::Path,
) -> Result<(), String> {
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
    if coreclr::first_coreclr_runtime_config(&scripts_dir).is_some() {
        return coreclr::load_coreclr_scripts(app, &scripts_dir);
    }
    if nativeaot::load_native_scripts(app, &scripts_dir) {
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

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub(super) fn collect_files(
    dir: &std::path::Path,
) -> Result<Vec<std::path::PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    Ok(files)
}

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
fn collect_files_inner(
    dir: &std::path::Path,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "scripting"))]
mod tests {
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::run_registered_script_dispatch_scope;

    fn reject_scope(
        _world: &mut acacia_ecs::World,
        _callback: &mut dyn FnMut(&mut acacia_ecs::World),
    ) -> bool {
        false
    }

    fn invoke_then_reject_scope(
        world: &mut acacia_ecs::World,
        callback: &mut dyn FnMut(&mut acacia_ecs::World),
    ) -> bool {
        callback(world);
        false
    }

    fn double_invoke_scope(
        world: &mut acacia_ecs::World,
        callback: &mut dyn FnMut(&mut acacia_ecs::World),
    ) -> bool {
        callback(world);
        callback(world);
        true
    }

    fn swallow_panic_scope(
        world: &mut acacia_ecs::World,
        callback: &mut dyn FnMut(&mut acacia_ecs::World),
    ) -> bool {
        let _ = catch_unwind(AssertUnwindSafe(|| callback(world)));
        true
    }

    #[test]
    fn no_invocation_rejection_is_retryable() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_script_cs::dispatch::ScriptDispatchScope::new(
            reject_scope,
        ));
        let mutations = Cell::new(0usize);

        assert_eq!(
            run_registered_script_dispatch_scope(&mut world, |_| {
                mutations.set(mutations.get() + 1);
            }),
            Err("ScriptDispatchScope rejected managed user callback")
        );
        assert_eq!(mutations.get(), 0);
    }

    #[test]
    fn invoke_then_reject_is_fatal_after_one_mutation() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_script_cs::dispatch::ScriptDispatchScope::new(
            invoke_then_reject_scope,
        ));
        let mutations = Cell::new(0usize);

        let result = catch_unwind(AssertUnwindSafe(|| {
            let _ = run_registered_script_dispatch_scope(&mut world, |_| {
                mutations.set(mutations.get() + 1);
            });
        }));

        assert!(result.is_err());
        assert_eq!(mutations.get(), 1);
    }

    #[test]
    fn double_invocation_is_fatal_after_one_mutation() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_script_cs::dispatch::ScriptDispatchScope::new(
            double_invoke_scope,
        ));
        let mutations = Cell::new(0usize);

        let result = catch_unwind(AssertUnwindSafe(|| {
            let _ = run_registered_script_dispatch_scope(&mut world, |_| {
                mutations.set(mutations.get() + 1);
            });
        }));

        assert!(result.is_err());
        assert_eq!(mutations.get(), 1);
    }

    #[test]
    fn swallowed_mutation_panic_is_fatal() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_script_cs::dispatch::ScriptDispatchScope::new(
            swallow_panic_scope,
        ));

        let result = catch_unwind(AssertUnwindSafe(|| {
            let _ = run_registered_script_dispatch_scope(&mut world, |_| {
                panic!("mutation failed");
            });
        }));

        assert!(result.is_err());
    }
}
