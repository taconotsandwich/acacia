use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::World;

use crate::script_commands::{
    exit_deferred, is_deferred, push_command, take_commands, take_leaked_reserved_roots,
    CoreCommand, DeferredCommandScope, DeferredWorldScope,
};

/// A world plus a clean command buffer, so one test never reads another's
/// residue on a reused thread.
fn setup() -> World {
    while is_deferred() {
        exit_deferred();
    }
    let _ = take_commands();
    let _ = take_leaked_reserved_roots();
    World::new()
}

#[test]
fn drop_without_write_access_leaks_a_reserved_root_instead_of_panicking() {
    let mut world = setup();
    let source = world.spawn();
    let root = world.reserve_entity();

    let payload = catch_unwind(AssertUnwindSafe(|| {
        let _scope = DeferredCommandScope::enter_without_write_access(&world);
        push_command(CoreCommand::CloneRecursiveInto { source, root });
        panic!("script panicked inside a deferred scope");
    }))
    .expect_err("the injected panic must reach the caller");

    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some("script panicked inside a deferred scope"),
        "the scope must not replace the original panic payload"
    );
    let leaked = take_leaked_reserved_roots();
    assert_eq!(leaked.len(), 1, "the rollback must record the leaked root");
    assert_eq!(leaked.first().copied(), Some(root));
    assert!(
        world.is_alive(root),
        "the reservation is leaked, not released"
    );
    assert!(!is_deferred(), "the scope still leaves deferred mode");
    assert!(
        take_commands().is_empty(),
        "the rollback still discards the scope's suffix"
    );
}

#[test]
fn drop_during_unwind_survives_a_drained_command_buffer() {
    let mut world = setup();
    let source = world.spawn();
    let root = world.reserve_entity();

    let payload = catch_unwind(AssertUnwindSafe(|| {
        let _scope = DeferredCommandScope::enter_without_write_access(&world);
        push_command(CoreCommand::CloneRecursiveInto { source, root });
        // A flush under a live scope bumps the generation the checkpoint
        // captured. The rollback must report that, not assert it: this drop
        // runs while the panic below unwinds.
        let _ = take_commands();
        panic!("script panicked over a drained buffer");
    }))
    .expect_err("the injected panic must reach the caller");

    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some("script panicked over a drained buffer"),
        "a violated checkpoint must not replace the original panic payload"
    );
    assert!(!is_deferred(), "the scope still leaves deferred mode");
}

#[test]
fn drop_with_write_access_still_releases_the_reserved_root() {
    let mut world = setup();
    let source = world.spawn();
    let root = world.reserve_entity();

    {
        let _scope = DeferredWorldScope::enter(&mut world);
        push_command(CoreCommand::CloneRecursiveInto { source, root });
    }

    assert!(
        !world.is_alive(root),
        "a scope that owns the world still releases the reservation"
    );
    assert!(
        take_leaked_reserved_roots().is_empty(),
        "nothing leaks when the rollback can release"
    );
    assert!(!is_deferred());
    assert!(take_commands().is_empty());
}
