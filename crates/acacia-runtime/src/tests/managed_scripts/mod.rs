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
