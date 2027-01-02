//! The event-identity seam, exercised in-process.
//!
//! These cover the *name* half of the seam - derivation, allowlist resolution,
//! caching, the declared-arm gate, and the read semantics a script sees (whole
//! batch, non-draining, one frame's visibility). The half that only a real plugin
//! can break (the host and the script minting different `TypeId`s for the same
//! event) is pinned by the dylib-crossing test in `acacia-runtime`, because a unit
//! test here shares one compilation graph with the host and would pass either way.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use acacia_core::engine::EntityBits;
use alloc::sync::Arc;
use alloc::vec;
use core::any::TypeId;

use acacia_ecs::{Access, Event, Resource, World, WorldAccess};

use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::{Events, ScriptCtx, ScriptSeams};
use crate::mask::Callback;

#[derive(PartialEq, Debug)]
struct Bumped(u32);
impl Event for Bumped {}

/// Exposed to scripts but never registered in the world, to exercise the
/// "allowed, no queue" path.
struct AbsentEvent;
impl Event for AbsentEvent {}

/// An event the host never exposes to scripts: it has a live queue, but no entry
/// in the allowlist and therefore no cross-boundary identity.
#[derive(PartialEq, Debug)]
struct UnexposedEvent(u32);
impl Event for UnexposedEvent {}

/// A resource, only so the seams carry a non-empty resource allowlist too and the
/// two axes are proven independent.
#[derive(Default)]
struct Score;
impl Resource for Score {}

/// Seams over an allowlist exposing `Bumped` and `AbsentEvent` (but not
/// `UnexposedEvent`), the way boot wiring builds it.
fn seams_exposing_bumped() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<Score>();
    let mut events = EventAccessRegistry::new();
    events.register::<Bumped>();
    events.register::<AbsentEvent>();
    ScriptSeams::new(Arc::new(resources), Arc::new(events))
}

/// A world with `Bumped` and `UnexposedEvent` queues, carrying `events` in the
/// front buffer (the state a frame's swap leaves behind).
fn world_with_bumps(events: impl IntoIterator<Item = u32>) -> World {
    let mut world = World::new();
    world.register_event::<Bumped>();
    world.register_event::<UnexposedEvent>();
    for value in events {
        world.send_event(Bumped(value));
    }
    world.send_event(UnexposedEvent(99));
    world.swap_events();
    world
}

#[test]
fn events_read_back_through_generics() {
    let mut world = world_with_bumps([1, 2, 3]);
    let entity = world.spawn();

    let seams = seams_exposing_bumped();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    let seen: Vec<u32> = Events::read::<Bumped>(&ctx).iter().map(|e| e.0).collect();
    assert_eq!(seen, vec![1, 2, 3], "the whole batch, in publication order");
    // Exposed but with no queue in the world: an empty stream, not a panic.
    assert!(Events::read::<AbsentEvent>(&ctx).is_empty());
}

/// The canonical name is the type's last `::` segment, on both sides of the
/// boundary - what the host registers under and what a script resolves through.
#[test]
fn canonical_event_name_is_the_bare_type_ident() {
    assert_eq!(crate::access::event_name::<Bumped>(), "Bumped");
}

/// An event the host never exposed has no cross-boundary identity, so it reads
/// back empty even though its queue is sitting in the world with events in it -
/// uniformly in-process and from a plugin, which is the point of the seam.
#[test]
fn unexposed_event_is_unreachable_even_when_published() {
    let mut world = world_with_bumps([5]);
    let entity = world.spawn();

    let seams = seams_exposing_bumped();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert!(Events::read::<UnexposedEvent>(&ctx).is_empty());
    // The exposed one beside it still resolves, so this is not a dead seam.
    assert_eq!(Events::read::<Bumped>(&ctx).len(), 1);
}

/// Reading never drains: two reads in one frame - and, by the same token, two
/// scripts - each see the whole batch.
#[test]
fn reading_a_stream_does_not_consume_it() {
    let mut world = world_with_bumps([7, 8]);
    let entity = world.spawn();

    let seams = seams_exposing_bumped();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    let first: Vec<u32> = Events::read::<Bumped>(&ctx).iter().map(|e| e.0).collect();
    let second: Vec<u32> = Events::read::<Bumped>(&ctx).iter().map(|e| e.0).collect();
    assert_eq!(first, vec![7, 8]);
    assert_eq!(second, first, "a second reader sees the same batch");
}

/// Exactly-once falls out of the engine's per-frame buffer swap: a batch is
/// visible for one frame's worth of reads and retired by the next swap.
#[test]
fn a_batch_is_visible_for_one_frame_then_gone() {
    let mut world = world_with_bumps([4]);
    let entity = world.spawn();
    let seams = seams_exposing_bumped();

    {
        let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        assert_eq!(Events::read::<Bumped>(&ctx).len(), 1);
    }

    world.swap_events();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert!(
        Events::read::<Bumped>(&ctx).is_empty(),
        "the next frame's swap retires the batch"
    );
}

/// A resolved event is looked up in the allowlist exactly once per type; a miss
/// is not cached, so exposing an event later would take effect.
#[test]
fn event_seam_is_looked_up_at_most_once_per_type() {
    let mut world = world_with_bumps([1]);
    let entity = world.spawn();

    let seams = seams_exposing_bumped();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(seams.events().lookups(), 0);
    let _ = Events::read::<Bumped>(&ctx);
    assert_eq!(seams.events().lookups(), 1);
    let _ = Events::read::<Bumped>(&ctx);
    assert_eq!(
        seams.events().lookups(),
        1,
        "a cached event must not re-hit the allowlist"
    );

    // A distinct exposed type costs exactly one more lookup, then caches.
    let _ = Events::read::<AbsentEvent>(&ctx);
    let _ = Events::read::<AbsentEvent>(&ctx);
    assert_eq!(seams.events().lookups(), 2);

    // A miss is never cached.
    let _ = Events::read::<UnexposedEvent>(&ctx);
    let _ = Events::read::<UnexposedEvent>(&ctx);
    assert_eq!(seams.events().lookups(), 4);

    // The resource seam is a separate counter: the axes do not share a cache.
    assert_eq!(seams.resources().lookups(), 0);
}

// ---- The declared arm still gates ------------------------------------------

/// Build a declared-access context over `access`, the shape the parallel runner
/// hands a declared script.
///
/// # Safety
///
/// `world` and `access` must outlive the returned context.
fn declared_ctx<'w>(world: &'w mut World, access: &'w Access, seams: &'w ScriptSeams) -> ScriptCtx<'w> {
    let entity = world.spawn();
    {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(world),
            access,
            seams,
            "test_game::Reader",
            Callback::Update,
        )
    }
}

/// A declared read of an event the script declared is allowed, and reaches the
/// same batch the exclusive arm sees.
#[test]
fn a_declared_event_read_is_allowed_and_reaches_the_batch() {
    let mut world = world_with_bumps([11, 12]);

    let seams = seams_exposing_bumped();
    // In-process the host id *is* `TypeId::of::<Bumped>()`, which is what
    // `resolve_script_access` puts in a resolved `Access`; the seam hands the gate
    // that same id from a plugin, where the local `TypeId` would differ.
    let mut access = Access::new();
    access.add_event_read(TypeId::of::<Bumped>());

    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let ctx = { declared_ctx(&mut world, &access, &seams) };
    let seen: Vec<u32> = Events::read::<Bumped>(&ctx).iter().map(|e| e.0).collect();
    assert_eq!(seen, vec![11, 12]);
}

/// The gate compares the *host* id the seam issued against the resolved `Access`,
/// which is keyed by host ids too - so an undeclared read raises the designed
/// violation, naming the event and the clause that would permit it.
#[test]
#[should_panic(expected = "read event `Bumped`")]
fn an_undeclared_event_read_raises_the_designed_violation() {
    let mut world = world_with_bumps([1]);

    let seams = seams_exposing_bumped();
    let access = Access::new();
    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let ctx = { declared_ctx(&mut world, &access, &seams) };
    let _ = Events::read::<Bumped>(&ctx);
}

/// The violation names the exact clause an author has to add.
#[test]
#[should_panic(expected = "add `event_read(Bumped)`")]
fn the_event_violation_names_the_clause_that_would_permit_it() {
    let mut world = world_with_bumps([1]);

    let seams = seams_exposing_bumped();
    let access = Access::new();
    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let ctx = { declared_ctx(&mut world, &access, &seams) };
    let _ = Events::read::<Bumped>(&ctx);
}

/// Declaring one stream does not license another.
#[test]
#[should_panic(expected = "read event `Bumped`")]
fn declaring_one_event_does_not_license_another() {
    let mut world = world_with_bumps([1]);

    let seams = seams_exposing_bumped();
    let mut access = Access::new();
    access.add_event_read(TypeId::of::<AbsentEvent>());
    // SAFETY: `world`, `access` and `seams` all outlive `ctx`.
    let ctx = { declared_ctx(&mut world, &access, &seams) };
    let _ = Events::read::<Bumped>(&ctx);
}

// ---- Sending --------------------------------------------------------------

/// A send lands in the world's own ECS queue: invisible to this frame's
/// readers, then the whole batch after the next swap, exactly as an
/// `EventWriter` publish would be.
#[test]
fn a_send_lands_in_the_ecs_queue_after_the_next_swap() {
    let mut world = world_with_bumps([1]);
    let entity = world.spawn();
    let seams = seams_exposing_bumped();

    {
        let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        Events::send(&mut ctx, Bumped(20));
        Events::send(&mut ctx, Bumped(21));
        let seen: Vec<u32> = Events::read::<Bumped>(&ctx).iter().map(|e| e.0).collect();
        assert_eq!(seen, vec![1], "a send is not readable in the frame it was made");
    }

    world.swap_events();
    let sent: Vec<u32> = world
        .read_events::<Bumped>()
        .expect("Bumped has a queue")
        .iter()
        .map(|e| e.0)
        .collect();
    assert_eq!(sent, vec![20, 21], "the next frame reads both sends, in order");
}

/// An event the host never exposed has no cross-boundary identity, so a send
/// is refused and its queue stays untouched even though one exists.
#[test]
fn a_send_of_an_unexposed_event_is_refused() {
    let mut world = world_with_bumps([]);
    world.swap_events();
    let entity = world.spawn();
    let seams = seams_exposing_bumped();

    {
        let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        Events::send(&mut ctx, UnexposedEvent(3));
    }

    world.swap_events();
    assert!(
        world.read_events::<UnexposedEvent>().expect("queue exists").is_empty(),
        "a refused send must not reach the queue"
    );
}

/// Exposed but with no queue in the world: the send is refused rather than
/// panicking the way an unregistered `Events::send` would.
#[test]
fn a_send_with_no_queue_in_the_world_is_refused() {
    let mut world = world_with_bumps([]);
    let entity = world.spawn();
    let seams = seams_exposing_bumped();

    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    Events::send(&mut ctx, AbsentEvent);
    assert!(Events::read::<AbsentEvent>(&ctx).is_empty());
}

/// A declared script's parallel callback has no event-write clause to
/// serialize the push, so a send there raises the designed violation.
#[test]
#[should_panic(expected = "called `Events::send` in Update")]
fn a_declared_send_raises_the_structural_violation() {
    let mut world = world_with_bumps([]);

    let seams = seams_exposing_bumped();
    let mut access = Access::new();
    access.add_event_read(TypeId::of::<Bumped>());
    let mut ctx = declared_ctx(&mut world, &access, &seams);
    Events::send(&mut ctx, Bumped(1));
}

// ---- Targeted events (send_to / read_for) ---------------------------------

#[test]
fn send_to_is_readable_for_target_only_after_swap_and_does_not_consume() {
    let mut world = world_with_bumps([]);
    world.swap_events();
    let sender = world.spawn();
    let target = world.spawn();
    let other = world.spawn();
    let seams = seams_exposing_bumped();

    {
        let mut ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        Events::send_to(&mut ctx, target, Bumped(10));
        Events::send_to(&mut ctx, target, Bumped(11));
        assert!(Events::read_for::<Bumped>(&ctx, target).is_empty());
    }

    world.swap_events();
    {
        let ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        assert!(Events::read::<Bumped>(&ctx).is_empty());
        let first: Vec<u32> = Events::read_for::<Bumped>(&ctx, target).iter().map(|e| e.0).collect();
        let second: Vec<u32> = Events::read_for::<Bumped>(&ctx, target).iter().map(|e| e.0).collect();
        assert_eq!(first, vec![10, 11]);
        assert_eq!(second, first);
        assert!(Events::read_for::<Bumped>(&ctx, other).is_empty());
    }

    world.swap_events();
    let ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert!(Events::read_for::<Bumped>(&ctx, target).is_empty());
}

#[test]
fn send_to_refuses_dead_target_and_reused_index_sees_no_old_events() {
    let mut world = world_with_bumps([]);
    world.swap_events();
    let sender = world.spawn();
    let target = world.spawn();
    let seams = seams_exposing_bumped();

    {
        let mut ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        Events::send_to(&mut ctx, target, Bumped(7));
    }
    world.swap_events();
    {
        let mut ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        Events::send_to(&mut ctx, target, Bumped(8));
    }

    assert!(world.despawn(target));
    {
        let mut ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        Events::send_to(&mut ctx, target, Bumped(9));
        assert!(Events::read_for::<Bumped>(&ctx, target).is_empty());
    }

    let reused = world.spawn();
    assert_eq!(reused.index(), target.index());
    assert_ne!(reused.generation(), target.generation());
    {
        let ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        assert!(Events::read_for::<Bumped>(&ctx, reused).is_empty());
    }
    world.swap_events();
    let ctx = ScriptCtx::new(sender, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert!(Events::read_for::<Bumped>(&ctx, reused).is_empty());
    assert!(Events::read_for::<Bumped>(&ctx, target).is_empty());
}

#[test]
fn send_to_refuses_unexposed_and_unregistered_events() {
    let mut world = world_with_bumps([]);
    let target = world.spawn();
    let seams = seams_exposing_bumped();
    let mut ctx = ScriptCtx::new(target, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    Events::send_to(&mut ctx, target, UnexposedEvent(1));
    Events::send_to(&mut ctx, target, AbsentEvent);
    drop(ctx);

    world.swap_events();
    assert!(world.read_events::<UnexposedEvent>().expect("queue exists").is_empty());
    let ctx = ScriptCtx::new(target, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert!(Events::read_for::<UnexposedEvent>(&ctx, target).is_empty());
    assert!(Events::read_for::<AbsentEvent>(&ctx, target).is_empty());
}

#[test]
fn a_declared_read_for_requires_event_read_and_reaches_the_batch() {
    let mut world = world_with_bumps([]);
    world.swap_events();
    let target = world.spawn();
    assert!(world.send_event_to(target, Bumped(42)));
    world.swap_events();

    let seams = seams_exposing_bumped();
    let mut access = Access::new();
    access.add_event_read(TypeId::of::<Bumped>());
    let ctx = declared_ctx(&mut world, &access, &seams);
    let seen: Vec<u32> = Events::read_for::<Bumped>(&ctx, target).iter().map(|e| e.0).collect();
    assert_eq!(seen, vec![42]);
}

#[test]
#[should_panic(expected = "read event `Bumped`")]
fn an_undeclared_read_for_raises_the_designed_violation() {
    let mut world = world_with_bumps([]);
    let target = world.spawn();
    let seams = seams_exposing_bumped();
    let access = Access::new();
    let ctx = declared_ctx(&mut world, &access, &seams);
    let _ = Events::read_for::<Bumped>(&ctx, target);
}

#[test]
#[should_panic(expected = "called `Events::send_to` in Update")]
fn a_declared_send_to_raises_the_structural_violation() {
    let mut world = world_with_bumps([]);
    let target = world.spawn();
    let seams = seams_exposing_bumped();
    let mut access = Access::new();
    access.add_event_read(TypeId::of::<Bumped>());
    let mut ctx = declared_ctx(&mut world, &access, &seams);
    Events::send_to(&mut ctx, target, Bumped(1));
}
