//! The event-stream identity seam: a host-supplied allowlist mapping an event
//! type's canonical *name* to its real host [`TypeId`], plus the typed scoped
//! reader a script reaches the stream through.
//!
//! # Why events need a seam at all
//!
//! [`Events`](acacia_ecs::Events) is a `TypeId`-keyed map of double-buffered
//! queues and the engine has no event *name* registry, so nothing outside the
//! type system says which streams a script may observe. The declared-access
//! model needs exactly that: an `event_read(..)` clause is a name, and it has to
//! become a real [`TypeId`] on the script's [`Access`](acacia_ecs::Access) - or
//! a hard load error. This allowlist is that mapping, the twin of
//! [`ResourceAccessRegistry`](super::ResourceAccessRegistry) on the event axis
//! and of [`ComponentIds`](crate::ctx::ComponentIds) on the component one: the host
//! registers the curated set of streams it exposes, and both a declaration and a
//! live `Events::read::<E>(cx)` resolve through the one table, so they cannot
//! disagree about what a name means.
//!
//! # Reading, not draining
//!
//! [`read_event_stream`] is a *shared* projection of the stream's front buffer,
//! exactly what [`EventReader`](acacia_ecs::EventReader) hands an ordinary
//! system. It never drains, so every script that reads a stream in a frame sees
//! the whole batch: one script consuming an event cannot hide it from another.
//! Delivery is exactly-once per frame because the engine swaps the double buffer
//! once at the top of each frame, so a batch is readable for exactly one frame
//! and then gone - the same lifetime an `EventReader`-taking system observes.

use alloc::borrow::ToOwned;
use alloc::string::String;
use core::any::TypeId;

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{Borrow, Entity, Event, WorldAccess};

use super::base_type_name;

/// One exposed event stream's host-side identity: the real host [`TypeId`] and
/// the host's layout for the element type.
///
/// # Layout handshake
///
/// The entry is what a declared `event_read` name and a script's
/// `Events::read::<E>(cx)` both resolve to; the batch itself comes back through
/// [`read_event_stream`], which borrows `E`'s queue under its own identity and
/// hands the caller a guard rather than an address. The registry carries the
/// host's [`size`](Self::size)/[`align`](Self::align) so a name that resolves to
/// a *different* element type than the caller's `E` is caught instead of quietly
/// diverging - the same handshake the resource seam makes (see
/// [`ResourceAccessor`](super::ResourceAccessor)), checked where a declaration
/// carries a layout claim (access resolution) and at first runtime touch
/// ([`EventIds::resolve`](crate::ctx::EventIds)).
#[derive(Clone, Copy, Debug)]
pub struct EventAccessor {
    type_id: TypeId,
    size: usize,
    align: usize,
}

impl EventAccessor {
    /// The event's **host** [`TypeId`] - the identity the world's event map and
    /// every resolved [`Access`](acacia_ecs::Access) event read are keyed by.
    pub fn type_id(&self) -> TypeId {
        self.type_id
    }

    /// The host's `size_of` for the event element type.
    pub fn size(&self) -> usize {
        self.size
    }

    /// The host's `align_of` for the event element type.
    pub fn align(&self) -> usize {
        self.align
    }
}

/// Shared scoped read of `E`'s front buffer through the world view the caller
/// already holds.
///
/// The returned guard **is** the batch: it keeps the queue's borrow cell
/// read-locked for as long as the caller holds it, and its lifetime is the world
/// view's, so the slice can neither outlive the access it came from nor be
/// walked while a writer pushes to - or a swap retires - the same queue. Either
/// overlap raises the cell's designed `already borrowed` panic instead. `None`
/// when the world has no queue registered for `E`.
///
/// The view is *shared* on purpose, so this is equally valid from an exclusive
/// context and inside a declared parallel window: `Events` hands out per-stream
/// borrows through `&self`, so a concurrent worker on a different stream is
/// never aliased.
pub fn read_event_stream<'w, E: Event>(world: WorldAccess<'w>) -> Option<Borrow<'w, [E]>> {
    world.events().read_queue::<E>()
}

/// Shared scoped read of `E`'s targeted front buffer for `target`.
pub fn read_targeted_event_stream<'w, E: Event>(world: WorldAccess<'w>, target: Entity) -> Option<Borrow<'w, [E]>> {
    world.events().read_queue_for::<E>(target)
}

/// Push `event` into `E`'s back buffer through the world view the caller
/// already holds, the write an `EventWriter` makes. Answers whether the world
/// has a queue for `E`; with none the event is dropped.
///
/// The queue's cell is write-borrowed only for the push, so a caller still
/// holding a [`read_event_stream`] guard on the same stream raises the cell's
/// designed `already borrowed` panic rather than aliasing the batch.
pub(crate) fn send_event<E: Event>(world: WorldAccess<'_>, event: E) -> bool {
    let events = world.events();
    if events.read_queue::<E>().is_none() {
        return false;
    }
    events.send_queue::<E>().send(event);
    true
}

/// Push `event` into `E`'s targeted back buffer for `target`. Answers whether
/// the world has a queue for `E`; callers check entity liveness beforehand.
pub(crate) fn send_targeted_event<E: Event>(world: WorldAccess<'_>, target: Entity, event: E) -> bool {
    let events = world.events();
    if events.read_queue::<E>().is_none() {
        return false;
    }
    events.send_queue::<E>().send_to(target, event);
    true
}

/// The canonical script-facing name of event type `E`: the last `::` segment of
/// its [`type_name`](core::any::type_name)
/// (`acacia_physics3d::events::CollisionEvent3D` -> `"CollisionEvent3D"`).
///
/// The same derivation resources use ([`base_type_name`]), and the **one**
/// derivation both sides run: the host registers under it and a caller resolves
/// through it, so the key and the lookup cannot drift.
pub fn event_name<E: ?Sized>() -> &'static str {
    base_type_name::<E>()
}

/// A host-supplied allowlist mapping an event's canonical *name* to its host
/// identity ([`EventAccessor`]), so both declared `event_read` names *and* a
/// script's `Events::read::<E>(cx)` resolve through one table.
///
/// The engine keys event queues by [`TypeId`] alone and has no name registry, so
/// the host builds this from the concrete event types it chooses to expose to
/// scripts (a curated set that grows), registering each with
/// [`register`](Self::register). Resolution rejects any event name that is not
/// present, which keeps event access honest: only events the host can actually
/// name resolve, and to their *real* ids.
#[derive(Default, Clone, Debug)]
pub struct EventAccessRegistry {
    by_name: HashMap<String, EventAccessor>,
}

impl EventAccessRegistry {
    /// An empty registry (no event names resolve).
    pub fn new() -> Self {
        Self::default()
    }

    /// Expose event type `E` under its canonical [`event_name`].
    ///
    /// Everything stored is computed *here*, on the host: the id is
    /// `TypeId::of::<E>()`, so it matches the id the world keys `E`'s queue by,
    /// and the layout is the host's `size_of`/`align_of`, which is the half of
    /// the handshake a resolving caller checks its own layout against.
    pub fn register<E: Event>(&mut self) {
        self.by_name.insert(
            event_name::<E>().to_owned(),
            EventAccessor {
                type_id: TypeId::of::<E>(),
                size: core::mem::size_of::<E>(),
                align: core::mem::align_of::<E>(),
            },
        );
    }

    /// Resolve an event `name` to its host identity, or `None` if the name is not
    /// in the allowlist.
    pub fn resolve(&self, name: &str) -> Option<EventAccessor> {
        self.by_name.get(name).copied()
    }

    /// Number of exposed event names.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether no event names are exposed.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}
