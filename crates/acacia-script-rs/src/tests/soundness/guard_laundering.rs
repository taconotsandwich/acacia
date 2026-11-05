//! Pins for the four guard-laundering sites this crate used to carry.
//!
//! Every site takes a *checked* borrow out of an `acacia-ecs` `BorrowCell`. Each
//! one used to map that guard to a raw address, let the guard drop, and hand the
//! address to a caller that dereferenced it - so the lock that was supposed to
//! make the projection exclusive was released *before* the projection was used,
//! `BorrowCell`'s panic (the one designed diagnostic for an overlapping borrow)
//! never fired, and the "caller must hold no other reference" clause in each
//! site's `# Safety` block was enforced by nothing.
//!
//! All four now hand back the guard itself, so all four assert the *refusal*.
//! Each test drives the real production site, keeps what it got back alive, and
//! then takes an overlapping borrow of the very same cell: the overlap raises the
//! cell's own `already borrowed` / `already exclusively borrowed` diagnostic,
//! naming the resource or stream, and the refused writer is proved not to have
//! landed. Sites 1 to 3 were closed by Lane S commit 15 (the typed scoped
//! accessors that replaced the `extern "C"` thunks); site 4 by Lane S commit 11.
//!
//! Nothing here is a threading test. Every overlap is created and observed on
//! one thread, in a fixed order, so the outcome is the same on every run and
//! every host.

use alloc::string::String;
use alloc::sync::Arc;
use core::any::TypeId;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::{ComponentTypeId, Event, Resource, World, WorldAccess};

use crate::access::{
    EventAccessRegistry, ResourceAccessRegistry, read_event_stream, read_resource, write_resource,
};
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::lifecycle::NativeScriptStates;
use crate::{event_name, resource_name};

// ---- Fixtures --------------------------------------------------------------

/// A resource with no role beyond giving the two resource accessors something
/// real to project out of a live world.
#[derive(Debug)]
struct Probe {
    value: u32,
}
impl Resource for Probe {}

/// The event twin of [`Probe`], for the stream reader.
#[derive(Debug)]
struct Ping(u32);
impl Event for Ping {}

/// Seams over an allowlist exposing resource `R`, the way boot wiring builds
/// them. No event is exposed; the event pin drives its registry directly.
fn seams_exposing<R: Resource>() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<R>();
    ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
}

/// The borrow cell's own diagnostic, or a test failure naming what came back
/// instead of the expected refusal.
fn refusal(overlapping: Result<(), alloc::boxed::Box<dyn core::any::Any + Send>>) -> String {
    let payload = overlapping.expect_err("the overlapping borrow must be refused, not minted");
    payload
        .downcast_ref::<String>()
        .expect("the borrow cell panics with a formatted message")
        .clone()
}

// ---- Site 1: access/resources.rs - read_resource ----------------------------

/// Site: `read_resource::<R>` (`access/resources.rs`). It used to be a
/// host-instantiated `unsafe extern "C" fn(*const c_void) -> Option<NonNull<u8>>`
/// that called `Resources::borrow`, mapped the `MappedRwLockReadGuard` to
/// `NonNull::from(&*resource)` and let the guard drop as the `unsafe` block
/// ended; the caller cast the address to `&R` and read through it with no lock
/// held anywhere.
///
/// **Closed by Lane S commit 15**, `refactor(script-rs): replace the resource
/// access thunks with typed scoped accessors`. It is now a safe generic taking
/// the caller's `WorldAccess<'_>` and returning `Borrow<'_, R>`, so the guard is
/// the projection and the lock covers every read through it.
#[test]
fn read_resource_refuses_an_overlapping_exclusive_borrow() {
    let mut world = World::new();
    world.insert_resource(Probe { value: 7 });

    let mut allowlist = ResourceAccessRegistry::new();
    allowlist.register::<Probe>();
    let accessor = allowlist
        .resolve(resource_name::<Probe>())
        .expect("Probe was just registered on the allowlist");
    assert_eq!(
        accessor.type_id(),
        TypeId::of::<Probe>(),
        "the allowlist answers with the host id the world is keyed by"
    );

    let view = WorldAccess::from_shared(&world);
    let projection = read_resource::<Probe>(view).expect("Probe is present in the world");
    assert_eq!(
        projection.value, 7,
        "the accessor reaches the live resource"
    );

    // THE PIN. The shared projection *is* the slot's read guard, so an exclusive
    // borrow taken on top of it finds the cell locked and raises the designed
    // diagnostic instead of being handed a second, unguarded projection.
    let overlapping = catch_unwind(AssertUnwindSafe(|| {
        let mut exclusive = write_resource::<Probe>(view).expect("Probe is present in the world");
        exclusive.value = 99;
    }));
    assert_eq!(projection.value, 7, "the live projection is still readable");
    drop(projection);

    let message = refusal(overlapping);
    assert!(
        message.contains("Probe") && message.contains("already borrowed"),
        "the refusal must be the borrow cell's own diagnostic naming the \
         resource, got: {message}"
    );

    // Same slot, so the overlap was real - and the refused writer never landed.
    assert_eq!(
        read_resource::<Probe>(view)
            .expect("Probe is present in the world")
            .value,
        7,
        "the refused exclusive borrow left the slot untouched"
    );
}

// ---- Site 2: access/resources.rs - write_resource ---------------------------

/// Site: `write_resource::<R>` (`access/resources.rs`) - the exclusive twin, with
/// the same history: `Resources::borrow_mut` mapped to `NonNull::from(&mut
/// *resource)`, the `MappedRwLockWriteGuard` dying at the end of the `unsafe`
/// block, and the caller left with an unguarded `&mut R`.
///
/// **Closed by Lane S commit 15**, the same deletion. The write guard now lives
/// as long as the caller's projection, so both a second exclusive borrow *and* a
/// shared read overlapping it are refused, each with the cell's matching
/// diagnostic.
#[test]
fn write_resource_refuses_every_overlapping_borrow() {
    let mut world = World::new();
    world.insert_resource(Probe { value: 1 });

    let mut allowlist = ResourceAccessRegistry::new();
    allowlist.register::<Probe>();
    let _accessor = allowlist
        .resolve(resource_name::<Probe>())
        .expect("Probe was just registered on the allowlist");

    let view = WorldAccess::from_shared(&world);
    let mut projection = write_resource::<Probe>(view).expect("Probe is present in the world");
    projection.value = 5;

    // THE PIN. Two exclusive projections of one resource is precisely what
    // `Resources`' per-slot `BorrowCell` exists to make impossible, and now that
    // the first one holds its guard it does.
    let second = catch_unwind(AssertUnwindSafe(|| {
        let mut second = write_resource::<Probe>(view).expect("Probe is present in the world");
        second.value += 1;
    }));
    // A shared read overlapping a live writer is refused too, with the cell's
    // other diagnostic.
    let shared = catch_unwind(AssertUnwindSafe(|| {
        let _reader = read_resource::<Probe>(view).expect("Probe is present in the world");
    }));
    drop(projection);

    let second = refusal(second);
    assert!(
        second.contains("Probe") && second.contains("already borrowed"),
        "a second exclusive borrow must be refused by the cell, got: {second}"
    );
    let shared = refusal(shared);
    assert!(
        shared.contains("Probe") && shared.contains("already exclusively borrowed"),
        "a shared borrow overlapping the writer must be refused by the cell, \
         got: {shared}"
    );

    assert_eq!(
        read_resource::<Probe>(view)
            .expect("Probe is present in the world")
            .value,
        5,
        "only the guarded write landed; neither refused overlap ran"
    );
}

// ---- Site 3: access/events.rs - read_event_stream ---------------------------

/// Site: `read_event_stream::<E>` (`access/events.rs`). It used to call
/// `Events::read_queue`, map the guard to `NonNull::from(&*slice)` plus a length
/// and drop the guard before returning, so the caller reconstituted a `&[E]` over
/// a queue nothing was holding. `Events` keys one `BorrowCell` per event type, so
/// the front buffer the reader walks and the back buffer a writer pushes to are
/// the *same* checked cell.
///
/// **Closed by Lane S commit 15** with its resource siblings, for the same
/// reason: the erased `extern "C"` signature was the thing that forced the
/// laundering. The batch is now the queue's live read guard.
#[test]
fn read_event_stream_refuses_an_overlapping_writer() {
    let mut world = World::new();
    world.register_event::<Ping>();
    world.send_event(Ping(1));
    world.send_event(Ping(2));
    // One swap puts the batch in the front buffer, which is what readers see.
    world.swap_events();

    let mut allowlist = EventAccessRegistry::new();
    allowlist.register::<Ping>();
    let accessor = allowlist
        .resolve(event_name::<Ping>())
        .expect("Ping was just registered on the allowlist");
    assert_eq!(
        accessor.type_id(),
        TypeId::of::<Ping>(),
        "the allowlist answers with the host id the queue is keyed by"
    );

    let front = read_event_stream::<Ping>(WorldAccess::from_shared(&world))
        .expect("Ping's queue is registered");
    assert_eq!(front.len(), 2, "the reader projects the whole front batch");
    assert_eq!(front[0].0, 1, "the reader addresses the live front buffer");

    // THE PIN. The reader holds the queue's cell, so an exclusive writer over
    // that same cell is refused while the batch is outstanding.
    let overlapping = catch_unwind(AssertUnwindSafe(|| {
        let mut queue = world.events().send_queue::<Ping>();
        queue.send(Ping(3));
    }));
    assert_eq!(front.len(), 2, "the outstanding batch is still walkable");
    drop(front);

    let message = refusal(overlapping);
    assert!(
        message.contains("Ping") && message.contains("already borrowed"),
        "the refusal must be the borrow cell's own diagnostic naming the \
         stream, got: {message}"
    );

    // The refused send never reached the back buffer, so the next swap retires
    // the batch and leaves nothing behind.
    world.swap_events();
    let after = read_event_stream::<Ping>(WorldAccess::from_shared(&world))
        .expect("Ping's queue is registered");
    assert!(
        after.is_empty(),
        "the refused writer pushed nothing onto the queue"
    );
}

// ---- Site 4: ctx/mod.rs - native_script_states_mut --------------------------

/// Site: `ScriptCtx::native_script_states_mut` (`ctx/mod.rs`), **closed by Lane
/// S commit 11**, `fix(script-rs): hold the NativeScriptStates write guard
/// across its use`. It used to map `Resources::borrow_mut::<NativeScriptStates>()`
/// to a `*mut` *inside* the `unsafe` block, so the guard dropped at the block's
/// end and the caller wrote through a pointer no lock covered. It now returns
/// the `BorrowMut` guard itself, so the slot stays locked for the whole write.
/// Its sole caller is `set_script_enabled` (`ctx/commands.rs`), which flips the
/// lifecycle bit through that guard.
///
/// The overlapping projection is a live exclusive borrow of the same slot - the
/// state a real script is in mid-callback, holding
/// `cx.resource_mut::<NativeScriptStates>()` while `cx.set_script_enabled(..)`
/// asks for the table. It is taken through [`write_resource`], the same host
/// accessor the script's own `resource_mut` goes through.
///
/// Both halves of the designed behaviour are asserted: the overlapping call is
/// refused with the cell's own diagnostic naming `NativeScriptStates`, and once
/// the overlap is gone the same call takes the guard, writes under it, and the
/// write is visible on the world's table.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks script enable state the lifecycle owns"
)]
fn native_script_states_mut_refuses_a_second_borrow_while_its_write_guard_is_held() {
    let mut world = World::new();
    world.insert_resource(NativeScriptStates::new());
    let entity = world.spawn();
    // Any script column id will do: the lifecycle table is a plain side map
    // keyed by `(entity, cid)` and validates neither half.
    let cid = ComponentTypeId::next_dynamic();

    let seams = seams_exposing::<NativeScriptStates>();
    {
        let view = WorldAccess::from_shared(&world);
        let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, view, &seams).for_instance(cid);

        // The script's own exclusive projection of the very table
        // `set_script_enabled` is about to write, held as a real guard.
        let outstanding = write_resource::<NativeScriptStates>(view)
            .expect("NativeScriptStates was installed above");

        // THE PIN. `set_script_enabled`'s exclusive arm asks
        // `native_script_states_mut` for the table while that guard is live, so
        // its `borrow_mut` finds the slot taken and raises the cell's panic
        // rather than minting a second exclusive projection on top.
        let overlapping = catch_unwind(AssertUnwindSafe(|| ctx.set_script_enabled(false)));
        drop(outstanding);

        let message = refusal(overlapping);
        assert!(
            message.contains("NativeScriptStates") && message.contains("already borrowed"),
            "the refusal must be the borrow cell's own diagnostic naming the \
             resource, got: {message}"
        );

        // With no overlap left the same call takes the guard, writes the bit
        // under it, and releases it at the end of the arm.
        ctx.set_script_enabled(false);
    }

    crate::transitions::land_pending_enables(
        &mut world,
        &ScriptSeams::default(),
        crate::invoke::FrameTiming::default(),
    );
    assert!(
        !world.is_instance_enabled_by_id(entity, cid, 0),
        "the guarded write landed on the world's lifecycle table"
    );
}
