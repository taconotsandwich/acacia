use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::run_registered_script_dispatch_scope;

/// A staged scripts tree can contain a directory symlink that points back at
/// one of its own ancestors. Deciding directory-ness with `Path::is_dir`
/// follows that link and walks the cycle again, so collection never reaches a
/// fixed point: it recurses until the kernel refuses the ever-growing path and
/// yields a tree full of paths that do not name distinct files. Collection must
/// read the entry's own type instead, report the link as a plain entry, and
/// terminate with exactly the three staged entries.
#[cfg(unix)]
#[test]
fn collect_files_does_not_descend_a_symlink_to_its_own_ancestor() {
    let root = tempfile::tempdir().expect("temp project dir");
    let scripts_dir = root.path().join("scripts");
    let nested = scripts_dir.join("nested");
    std::fs::create_dir_all(&nested).expect("create staged scripts tree");
    std::fs::write(scripts_dir.join("game.dll"), b"managed").expect("stage managed assembly");
    std::fs::write(nested.join("game.pdb"), b"symbols").expect("stage managed symbols");
    std::os::unix::fs::symlink("..", nested.join("cycle")).expect("stage ancestor symlink");

    let files = super::collect_files(&scripts_dir).expect("collection must terminate");

    assert_eq!(
        files,
        vec![
            scripts_dir.join("game.dll"),
            nested.join("cycle"),
            nested.join("game.pdb"),
        ]
    );
}

fn reject_scope(_world: &mut acacia_ecs::World, _callback: &mut dyn FnMut(&mut acacia_ecs::World)) -> bool {
    false
}

fn invoke_then_reject_scope(world: &mut acacia_ecs::World, callback: &mut dyn FnMut(&mut acacia_ecs::World)) -> bool {
    callback(world);
    false
}

fn double_invoke_scope(world: &mut acacia_ecs::World, callback: &mut dyn FnMut(&mut acacia_ecs::World)) -> bool {
    callback(world);
    callback(world);
    true
}

fn swallow_panic_scope(world: &mut acacia_ecs::World, callback: &mut dyn FnMut(&mut acacia_ecs::World)) -> bool {
    let _ = catch_unwind(AssertUnwindSafe(|| callback(world)));
    true
}

#[test]
fn no_invocation_rejection_is_retryable() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ScriptDispatchScope::new(reject_scope));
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

#[test]
fn load_managed_scripts_attempts_nativeaot_library_when_runtime_config_is_absent() {
    let root = tempfile::tempdir().expect("temp project dir");
    let data_dir = root.path().join("data");
    let scripts_dir = root.path().join("scripts");
    std::fs::create_dir_all(&data_dir).expect("create data dir");
    std::fs::create_dir_all(&scripts_dir).expect("create scripts dir");
    #[cfg(target_os = "macos")]
    let library_name = "game.dylib";
    #[cfg(target_os = "windows")]
    let library_name = "game.dll";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let library_name = "game.so";
    std::fs::write(scripts_dir.join(library_name), b"not-a-library").expect("stage dummy library");

    let mut app = acacia_app::App::new();
    let error = super::load_managed_scripts(&mut app, &data_dir).unwrap_err();
    assert!(
        error.contains("failed to load NativeAOT scripts"),
        "expected NativeAOT loader attempt for {library_name}, got: {error}"
    );
}
