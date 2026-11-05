//! The event-read access axis, from the declared name list to the host's
//! [`EventAccessRegistry`](crate::access::EventAccessRegistry).
//!
//! Two halves: resolution (a declared `event_read(..)` name becomes a real host
//! `TypeId` on the script's `Access`, or a hard error naming the offender) and
//! the registry's own behaviour (name derivation, and what the scoped reader
//! hands back over a live world). The declared *gate* those ids feed, and the
//! reads a `ScriptCtx` performs through them, live in the ctx tests.

use core::any::TypeId;

use acacia_ecs::{Access, World, WorldAccess};
use acacia_scripting_core::ScriptTypeId;

use super::*;

// ---- Resolution ------------------------------------------------------------

#[test]
fn resolves_declared_event_reads_to_host_type_ids() {
    let er = ["Bumped", "Scored"];
    let records = [record_ev::<Alpha>(
        "test_game::Alpha",
        &[],
        &[],
        &[],
        &[],
        &er,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");

    let access = resolved(&registry, "test_game::Alpha");
    let mut expected = Access::new();
    expected.add_event_read(TypeId::of::<Bumped>());
    expected.add_event_read(TypeId::of::<Scored>());
    assert_eq!(access.event_reads(), expected.event_reads());
}

/// An event read is a declaration like any other, so it alone makes a script
/// non-exclusive: it must be scheduled with an `Access` the executor can see, not
/// run alone by the exclusive runner.
#[test]
fn declaring_only_an_event_read_makes_a_script_declared() {
    let er = ["Bumped"];
    let records = [record_ev::<Alpha>(
        "test_game::Alpha",
        &[],
        &[],
        &[],
        &[],
        &er,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap();
    assert!(
        !entry.is_exclusive(),
        "an event read is a declaration; the script is not exclusive"
    );

    resolve_access(&world, &mut registry).expect("resolves");
    let access = resolved(&registry, "test_game::Alpha");
    let self_id = script_cid(&registry, "test_game::Alpha");
    assert!(access.component_writes().contains(&self_id));
    assert!(access.event_reads().contains(&TypeId::of::<Bumped>()));
}

/// Two scripts reading the same stream are both readers, so they parallelize -
/// the read/read rule the scheduler already applies to every other axis.
#[test]
fn two_event_readers_do_not_conflict() {
    let er = ["Bumped"];
    let records = [
        record_ev::<Alpha>("test_game::Alpha", &[], &[], &[], &[], &er),
        record_ev::<Beta>("test_game::Beta", &[], &[], &[], &[], &er),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");
    assert!(
        !resolved(&registry, "test_game::Alpha")
            .conflicts_with(resolved(&registry, "test_game::Beta"))
    );
}

#[test]
fn unknown_event_names_script_list_and_name() {
    let er = ["Mystery"];
    let records = [record_ev::<Alpha>(
        "test_game::Alpha",
        &[],
        &[],
        &[],
        &[],
        &er,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::UnknownEvent {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::EventRead,
            name: "Mystery".to_owned(),
        }
    );
    let msg = err.to_string();
    assert!(
        msg.contains("event_read") && msg.contains("Mystery"),
        "{msg}"
    );
}

// ---- The allowlist's own behaviour ------------------------------------------

#[test]
fn event_registry_maps_derived_names_to_real_type_ids() {
    let mut e = EventAccessRegistry::new();
    assert!(e.is_empty());
    e.register::<Bumped>();
    e.register::<Scored>();
    assert_eq!(e.len(), 2);
    assert_eq!(event_name::<Bumped>(), "Bumped");
    assert_eq!(
        e.resolve("Bumped").map(|a| a.type_id()),
        Some(TypeId::of::<Bumped>())
    );
    assert!(e.resolve("Absent").is_none());
    // Not the fully-qualified path: a plugin's module path differs from ours.
    assert!(e.resolve(core::any::type_name::<Bumped>()).is_none());
}

/// The registry mints the host `TypeId` where `register` is called - host side -
/// and the scoped reader borrows the world's real queue under it, whoever calls
/// it. It reads without draining and reports an unregistered stream as absent
/// rather than empty.
#[test]
fn event_readers_reach_the_live_stream_without_draining_it() {
    let mut world = World::new();
    world.register_event::<Bumped>();
    world.send_event(Bumped(7));
    // Published events land in the back buffer; the frame swap makes them current.
    world.swap_events();

    let mut e = EventAccessRegistry::new();
    e.register::<Bumped>();
    e.register::<Scored>();
    assert_eq!(
        e.resolve("Bumped").map(|a| a.type_id()),
        Some(TypeId::of::<Bumped>()),
        "the allowlist answers with the host id the queue is keyed by"
    );

    let view = WorldAccess::from_shared(&world);
    let batch = read_event_stream::<Bumped>(view).expect("stream is registered");
    assert_eq!(&batch[..], &[Bumped(7)]);
    drop(batch);

    // A second read sees the same batch: reading never consumes.
    let again = read_event_stream::<Bumped>(view).expect("still registered");
    assert_eq!(&again[..], &[Bumped(7)]);
    drop(again);

    // Exposed but never registered in the world: absent, not empty.
    assert!(read_event_stream::<Scored>(view).is_none());
}

/// The batch a reader holds is the queue's live read guard, so a writer that
/// would push into the very cell being walked is refused with the borrow cell's
/// own diagnostic rather than mutating underneath it.
#[test]
#[should_panic(expected = "already borrowed")]
fn a_live_event_guard_refuses_an_overlapping_writer() {
    let mut world = World::new();
    world.register_event::<Bumped>();
    world.send_event(Bumped(1));
    world.swap_events();

    let view = WorldAccess::from_shared(&world);
    let outstanding = read_event_stream::<Bumped>(view).expect("stream is registered");
    let _overlapping = world.events().send_queue::<Bumped>();
    drop(outstanding);
}

/// The next frame's swap retires the batch, which is what makes delivery
/// exactly-once for every reader: one frame of visibility, then gone.
#[test]
fn a_batch_is_visible_for_one_swap_then_retired() {
    let mut world = World::new();
    world.register_event::<Bumped>();
    world.send_event(Bumped(1));
    world.swap_events();

    let mut e = EventAccessRegistry::new();
    e.register::<Bumped>();
    assert!(e.resolve("Bumped").is_some(), "exposed");

    {
        let batch = read_event_stream::<Bumped>(WorldAccess::from_shared(&world))
            .expect("stream is registered");
        assert_eq!(batch.len(), 1);
    }

    // The swap needs the world exclusively, which the guard above has released.
    world.swap_events();
    let retired = read_event_stream::<Bumped>(WorldAccess::from_shared(&world))
        .expect("stream is registered");
    assert!(retired.is_empty(), "the batch is retired by the next swap");
}
