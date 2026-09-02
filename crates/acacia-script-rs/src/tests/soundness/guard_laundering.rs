//! Characterization pins for the four guard-laundering holes in this crate.
//!
//! Every one of the four does the same thing: it takes a *checked* borrow out of
//! an `acacia-ecs` `BorrowCell`, maps the guard to a raw address, lets the guard
//! drop, and hands the address to a caller that dereferences it. The lock that
//! is supposed to make the projection exclusive is therefore released *before*
//! the projection is used, so `BorrowCell`'s panic - the one designed diagnostic
//! for an overlapping borrow - never fires, and the "caller must hold no other
//! reference" clause in each site's `# Safety` block is enforced by nothing.
//!
//! These tests assert that **current, wrong** behaviour on purpose. Each one
//! drives the real production site, keeps the address it hands back, and then
//! takes an overlapping borrow of the very same cell - which today is *accepted*.
//! Every test names the Lane S commit that closes its site; when that commit
//! lands, the assertion here inverts (the overlapping borrow raises
//! `... is already borrowed`) and the test is rewritten to expect the panic.
//! That visible flip is the proof the hole closed rather than moved.
//!
//! Nothing here is a threading test. Every overlap is created and observed on
//! one thread, in a fixed order, so the outcome is the same on every run and
//! every host.

use alloc::sync::Arc;
use core::ffi::c_void;
use core::hint::black_box;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::{ComponentTypeId, Event, Resource, World};

use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::lifecycle::NativeScriptStates;
use crate::{event_name, resource_name};

// ---- Fixtures --------------------------------------------------------------

/// A resource with no role beyond giving the host's two resource accessors
/// something real to project out of a live world.
#[derive(Debug)]
struct Probe {
    value: u32,
}
impl Resource for Probe {}

/// The event twin of [`Probe`], for the stream reader.
#[derive(Debug)]
struct Ping(u32);
impl Event for Ping {}

/// The erased world address the host-instantiated accessors take. Shared
/// provenance: the accessors form a scoped shared world view and take their
/// write capability from the selected slot's `BorrowCell`, not from this
/// pointer.
fn world_addr(world: &World) -> *const c_void {
    (world as *const World).cast::<c_void>()
}

/// Seams over an allowlist exposing resource `R`, the way boot wiring builds
/// them. No event is exposed; the event pin drives its registry directly.
fn seams_exposing<R: Resource>() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<R>();
    ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
}

// ---- Site 1: access/resources.rs:96 - read_resource -------------------------

/// Site: `access/resources.rs:96`, `read_resource::<R>` - the host-instantiated
/// [`ResourceReadFn`](crate::ResourceReadFn). It calls `Resources::borrow`, maps
/// the `MappedRwLockReadGuard` to `NonNull::from(&*resource)`, and lets the
/// guard drop as the `unsafe` block ends. The caller then casts the address to
/// `&R` and reads through it with no lock held anywhere.
///
/// **Closed by Lane S commit 15**, `refactor(script-rs): replace the resource
/// access thunks with typed scoped accessors`. The
/// `unsafe extern "C" fn(*const c_void) -> Option<NonNull<u8>>` signature is
/// what *forces* the laundering - a `MappedRwLockReadGuard` is not `repr(C)`,
/// not pointer-sized and has a `Drop` - so the hole shuts only when the
/// signature goes. Once it has, the overlapping borrow below panics and this
/// assertion inverts.
#[test]
fn read_resource_hands_out_a_pointer_its_shared_guard_no_longer_covers() {
    let mut world = World::new();
    world.insert_resource(Probe { value: 7 });

    let mut allowlist = ResourceAccessRegistry::new();
    allowlist.register::<Probe>();
    let accessor = allowlist
        .resolve(resource_name::<Probe>())
        .expect("Probe was just registered on the allowlist");

    // The production site runs here: borrow, map, drop the guard, return the
    // address. What comes back is the caller's live shared projection of `Probe`.
    let projection = unsafe { (accessor.read_fn())(world_addr(&world)) }
        .expect("Probe is present in the world")
        .cast::<Probe>();
    assert_eq!(
        unsafe { (*projection.as_ptr()).value },
        7,
        "the accessor addresses the live resource"
    );

    // THE PIN. `ResourceReadFn`'s contract says the caller "must hold no mutable
    // reference to the same resource for the returned pointer's life". Nothing
    // enforces it: the slot's `BorrowCell` was unlocked on the way out, so an
    // *exclusive* borrow taken on top of the live shared projection is handed
    // over instead of raising the designed panic.
    let overlapping = catch_unwind(AssertUnwindSafe(|| {
        let mut exclusive = world
            .resources()
            .borrow_mut::<Probe>()
            .expect("Probe is present in the world");
        exclusive.value = 99;
    }));
    black_box(projection);
    assert!(
        overlapping.is_ok(),
        "current, wrong behaviour: an exclusive borrow overlapping the shared \
         projection `read_resource` handed out is accepted. Lane S commit 15 \
         inverts this - rewrite the assertion to expect the `already borrowed` \
         panic."
    );

    // Same slot, so the overlap was real rather than two unrelated resources.
    let after = unsafe { (accessor.read_fn())(world_addr(&world)) }
        .expect("Probe is present in the world")
        .cast::<Probe>();
    assert_eq!(
        unsafe { (*after.as_ptr()).value },
        99,
        "the overlapping writer mutated the slot the shared projection addresses"
    );

    std::println!(
        "PIN access/resources.rs:96 read_resource -> overlapping exclusive borrow \
         ACCEPTED (inverted by Lane S commit 15)"
    );
}

// ---- Site 2: access/resources.rs:113 - write_resource -----------------------

/// Site: `access/resources.rs:113`, `write_resource::<R>` - the host-instantiated
/// [`ResourceWriteFn`](crate::ResourceWriteFn). Identical shape to
/// [`read_resource`](read_resource_hands_out_a_pointer_its_shared_guard_no_longer_covers),
/// with `Resources::borrow_mut` and `NonNull::from(&mut *resource)`: the
/// `MappedRwLockWriteGuard` dies at the end of the `unsafe` block and the caller
/// gets an unguarded `&mut R`.
///
/// **Closed by Lane S commit 15**, `refactor(script-rs): replace the resource
/// access thunks with typed scoped accessors` - the same signature, the same
/// deletion. Afterwards the second exclusive borrow below panics.
#[test]
fn write_resource_hands_out_a_pointer_its_exclusive_guard_no_longer_covers() {
    let mut world = World::new();
    world.insert_resource(Probe { value: 1 });

    let mut allowlist = ResourceAccessRegistry::new();
    allowlist.register::<Probe>();
    let accessor = allowlist
        .resolve(resource_name::<Probe>())
        .expect("Probe was just registered on the allowlist");

    // The production site runs here, and the address it returns is the caller's
    // live *exclusive* projection of `Probe`.
    let projection = unsafe { (accessor.write_fn())(world_addr(&world)) }
        .expect("Probe is present in the world")
        .cast::<Probe>();
    unsafe { (*projection.as_ptr()).value = 5 };

    // THE PIN. Two exclusive projections of one resource is precisely what
    // `Resources`' per-slot `BorrowCell` exists to make impossible, and it would
    // panic - if the first one were still holding its guard. It is not.
    let overlapping = catch_unwind(AssertUnwindSafe(|| {
        let mut second = world
            .resources()
            .borrow_mut::<Probe>()
            .expect("Probe is present in the world");
        second.value += 1;
    }));
    black_box(projection);
    assert!(
        overlapping.is_ok(),
        "current, wrong behaviour: a second exclusive borrow overlapping the one \
         `write_resource` handed out is accepted. Lane S commit 15 inverts this - \
         rewrite the assertion to expect the `already borrowed` panic."
    );

    let after = unsafe { (accessor.read_fn())(world_addr(&world)) }
        .expect("Probe is present in the world")
        .cast::<Probe>();
    assert_eq!(
        unsafe { (*after.as_ptr()).value },
        6,
        "both exclusive projections addressed the one slot: 5 written through the \
         first, incremented through the second"
    );

    std::println!(
        "PIN access/resources.rs:113 write_resource -> second exclusive borrow \
         ACCEPTED (inverted by Lane S commit 15)"
    );
}

// ---- Site 3: access/events.rs:116 - read_event_stream -----------------------

/// Site: `access/events.rs:116`, `read_event_stream::<E>` - the host-instantiated
/// [`EventReadFn`](crate::EventReadFn). It calls `Events::read_queue`, maps the
/// guard to `NonNull::from(&*slice)` plus a length, and drops the guard before
/// returning, so the caller reconstitutes a `&[E]` over a queue nothing is
/// holding. `Events` keys one `BorrowCell` per event type, so the front buffer
/// the reader points into and the back buffer a writer pushes to are the *same*
/// checked cell.
///
/// **Closed by Lane S commit 15**, `refactor(script-rs): replace the resource
/// access thunks with typed scoped accessors` - the plan lists the events twin
/// under that commit for the same reason as its resource siblings: the erased
/// `extern "C"` signature is the thing that forces the laundering. Afterwards
/// the overlapping writer below panics.
#[test]
fn read_event_stream_hands_out_a_slice_its_guard_no_longer_covers() {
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

    let mut len = 0usize;
    let front = unsafe { (accessor.read_fn())(world_addr(&world), &mut len) }
        .expect("Ping's queue is registered")
        .cast::<Ping>();
    assert_eq!(len, 2, "the reader projects the whole front batch");
    assert_eq!(
        unsafe { (*front.as_ptr()).0 },
        1,
        "the accessor addresses the live front buffer"
    );

    // THE PIN. `EventReadFn`'s contract says the caller "must hold no mutable
    // reference to the same stream for the returned pointer's life". The queue's
    // cell is unlocked, so an exclusive writer over that same cell is handed out
    // while the reader's slice is still outstanding.
    let overlapping = catch_unwind(AssertUnwindSafe(|| {
        let mut queue = world.events().send_queue::<Ping>();
        queue.send(Ping(3));
    }));
    black_box(front);
    assert!(
        overlapping.is_ok(),
        "current, wrong behaviour: an exclusive writer overlapping the slice \
         `read_event_stream` handed out is accepted. Lane S commit 15 inverts \
         this - rewrite the assertion to expect the `already borrowed` panic."
    );

    // The overlapping writer really did land on the same queue.
    world.swap_events();
    let mut swapped_len = 0usize;
    let after = unsafe { (accessor.read_fn())(world_addr(&world), &mut swapped_len) }
        .expect("Ping's queue is registered")
        .cast::<Ping>();
    assert_eq!(
        swapped_len, 1,
        "the overlapping send reached the back buffer"
    );
    assert_eq!(unsafe { (*after.as_ptr()).0 }, 3);

    std::println!(
        "PIN access/events.rs:116 read_event_stream -> overlapping exclusive \
         writer ACCEPTED (inverted by Lane S commit 15)"
    );
}

// ---- Site 4: ctx/mod.rs:456-466 - native_script_states_mut ------------------

/// Site: `ctx/mod.rs:456-466`, `ScriptCtx::native_script_states_mut`. It maps
/// `Resources::borrow_mut::<NativeScriptStates>()` to a `*mut` *inside* the
/// `unsafe` block, so the guard drops at the block's end and line 465 derefs a
/// pointer no lock covers. Its sole caller is `set_script_enabled`
/// (`ctx/commands.rs`), which writes the lifecycle bit through that pointer.
///
/// **Closed by Lane S commit 11**, `fix(script-rs): hold the NativeScriptStates
/// write guard across its use` - return a guard-carrying value, or take a
/// closure that runs under the live guard, and update the sole caller.
///
/// The overlapping projection here is minted by the host resource seam, i.e. by
/// `write_resource` - the `access/resources.rs:113` site pinned above - because
/// that is the only production launderer of this same resource a caller can
/// hold across a `ScriptCtx` call, and it is exactly the state a real script is
/// in mid-callback: holding `cx.resource_mut::<NativeScriptStates>()` while
/// `cx.set_script_enabled(..)` mints a second one. The overlap therefore closes
/// when *both* guards are held, commit 11 here and commit 15 on the seam; at
/// that point this sequence raises `... NativeScriptStates is already borrowed`
/// and the assertion inverts.
#[test]
fn native_script_states_mut_writes_through_a_pointer_its_guard_no_longer_covers() {
    let mut world = World::new();
    world.insert_resource(NativeScriptStates::new());
    let entity = world.spawn();
    // Any script column id will do: the lifecycle table is a plain side map
    // keyed by `(entity, cid)` and validates neither half.
    let cid = ComponentTypeId::next_dynamic();

    let seams = seams_exposing::<NativeScriptStates>();
    {
        let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams).for_instance(cid);

        // The script's own exclusive projection of the very table
        // `set_script_enabled` is about to write. Kept as a raw pointer so it
        // stays outstanding across the call below, which is what a script
        // holding `cx.resource_mut::<NativeScriptStates>()` has.
        let outstanding: *mut NativeScriptStates = ctx
            .resource_mut::<NativeScriptStates>()
            .expect("exposed on the allowlist and present in the world");

        // THE PIN. `set_script_enabled`'s exclusive arm calls
        // `native_script_states_mut`, whose `borrow_mut` finds the slot free -
        // nobody is holding a guard - so a second exclusive projection of the
        // same resource is minted on top of `outstanding` and written through.
        let overlapping = catch_unwind(AssertUnwindSafe(|| ctx.set_script_enabled(false)));
        black_box(outstanding);
        assert!(
            overlapping.is_ok(),
            "current, wrong behaviour: `native_script_states_mut` mints a second \
             exclusive projection of NativeScriptStates over one the resource \
             seam already handed out, and the write through it is accepted. Lane \
             S commit 11 (with commit 15 on the seam) inverts this - rewrite the \
             assertion to expect the `already borrowed` panic."
        );
    }

    assert!(
        !world
            .get_resource::<NativeScriptStates>()
            .expect("installed above")
            .is_enabled(entity, cid),
        "the laundered write landed on the world's lifecycle table"
    );

    std::println!(
        "PIN ctx/mod.rs:456-466 native_script_states_mut -> overlapping exclusive \
         projection ACCEPTED (inverted by Lane S commit 11)"
    );
}
