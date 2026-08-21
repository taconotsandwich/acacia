//! The event-read access axis, from the declared name list to the host's
//! [`EventAccessRegistry`](crate::access::EventAccessRegistry).
//!
//! Two halves: resolution (a declared `event_read(..)` name becomes a real host
//! `TypeId` on the script's `Access`, or a hard error naming the offender) and
//! the registry's own behaviour (name derivation, and what the host-instantiated
//! reader hands back over a live world). The declared *gate* those ids feed, and
//! the reads a `ScriptCtx` performs through them, live in the ctx tests.

use core::any::TypeId;

use acacia_ecs::{Access, World};
use acacia_scripting_core::ScriptTypeId;

use super::*;

// ---- Resolution ------------------------------------------------------------

#[test]
fn resolves_declared_event_reads_to_host_type_ids() {
    let er = [an("Bumped"), an("Scored")];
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
    let er = [an("Bumped")];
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
    let er = [an("Bumped")];
    let records = [
        record_ev::<Alpha>("test_game::Alpha", &[], &[], &[], &[], &er),
        record_ev::<Beta>("test_game::Beta", &[], &[], &[], &[], &er),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");
    assert!(!resolved(&registry, "test_game::Alpha")
        .conflicts_with(resolved(&registry, "test_game::Beta")));
}

#[test]
fn unknown_event_names_script_list_and_name() {
    let er = [an("Mystery")];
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

/// The reader is instantiated where `register` is called - host side - so it
/// reaches the world's real queue whoever calls it. It reads without draining and
/// reports an unregistered stream as absent rather than empty.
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
    let addr = (&mut world as *mut World).cast::<core::ffi::c_void>();

    let bumped = e.resolve("Bumped").expect("exposed");
    let read = |len: &mut usize| unsafe { (bumped.read_fn())(addr, len) };

    let mut len = 0usize;
    let ptr = read(&mut len).expect("stream is registered");
    assert_eq!(len, 1);
    // SAFETY: the reader returned `len` live `Bumped`s from the front buffer.
    assert_eq!(unsafe { &*ptr.as_ptr().cast::<Bumped>() }, &Bumped(7));

    // A second read sees the same batch: reading never consumes.
    let mut len2 = 0usize;
    let ptr2 = read(&mut len2).expect("still registered");
    assert_eq!(len2, 1);
    assert_eq!(ptr2, ptr);

    // Exposed but never registered in the world: absent, not empty.
    let scored = e.resolve("Scored").expect("exposed");
    let mut none_len = 0usize;
    assert!(unsafe { (scored.read_fn())(addr, &mut none_len) }.is_none());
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
    let addr = (&mut world as *mut World).cast::<core::ffi::c_void>();
    let bumped = e.resolve("Bumped").expect("exposed");

    let mut len = 0usize;
    assert!(unsafe { (bumped.read_fn())(addr, &mut len) }.is_some());
    assert_eq!(len, 1);

    world.swap_events();
    let mut len_after = 0usize;
    assert!(unsafe { (bumped.read_fn())(addr, &mut len_after) }.is_some());
    assert_eq!(len_after, 0, "the batch is retired by the next swap");
}
