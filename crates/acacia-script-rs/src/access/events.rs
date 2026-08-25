//! The event-stream identity seam: a host-supplied allowlist mapping an event
//! type's canonical *name* to its real host [`TypeId`] and to a
//! host-instantiated stream reader.
//!
//! # Why events need a seam at all
//!
//! [`Events`](acacia_ecs::Events) is a `TypeId`-keyed map of double-buffered
//! queues, and a `TypeId` is process-global only within *one* compilation graph.
//! A script plugin cdylib is its own graph, so a plugin-side
//! `TypeId::of::<E>()` is a different number from the host's and
//! `World::read_events::<E>()` driven from plugin code misses silently - every
//! stream reads back empty. This is the identical landmine
//! [`ResourceAccessRegistry`](super::ResourceAccessRegistry) closes for
//! resources and [`ComponentIds`](crate::ComponentIds) closes for components,
//! and the shape of the fix is the same: the *name* is the cross-boundary
//! identity, and the host hands back the data.
//!
//! [`EventAccessRegistry::register`] is called on the host, so the reader fn
//! pointer it stores is monomorphized there and carries the **host** `TypeId`
//! internally. A plugin resolves its `E` to a name, looks the name up, and calls
//! the host's reader - an ordinary in-process indirect call.
//!
//! # Reading, not draining
//!
//! The reader is a *shared* projection of the stream's front buffer, exactly
//! what [`EventReader`](acacia_ecs::EventReader) hands an ordinary system. It
//! never drains, so every script that reads a stream in a frame sees the whole
//! batch: one script consuming an event cannot hide it from another. Delivery is
//! exactly-once per frame because the engine swaps the double buffer once at the
//! top of each frame, so a batch is readable for exactly one frame and then
//! gone - the same lifetime an `EventReader`-taking system observes.

use alloc::borrow::ToOwned;
use alloc::string::String;
use core::any::TypeId;
use core::ffi::c_void;
use core::ptr::NonNull;

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{Event, World, WorldAccess};

use super::base_type_name;

/// Reads an event stream's front buffer out of a world: returns the erased
/// address of the first element and writes the element count to `out_len`, or
/// `None` when the world has no queue registered for that event type.
///
/// The world is passed as an erased `*const World` so the signature is
/// pointer-only and identical on both sides of the plugin boundary.
///
/// # Safety
///
/// `world` must address one live [`World`], `out_len` one writable `usize`, and
/// the caller must hold no mutable reference to the same stream for the returned
/// pointer's life. The returned pointer is valid for `*out_len` elements of the
/// event type the accessor was instantiated with.
pub type EventReadFn =
    unsafe extern "C" fn(world: *const c_void, out_len: *mut usize) -> Option<NonNull<u8>>;

/// One exposed event stream's host-side identity: the real host [`TypeId`], the
/// host's layout for the element type, and the host-instantiated reader a
/// script reaches the stream through.
///
/// # Layout trust
///
/// The reader hands back an **erased** address the caller casts to its own
/// `&[E]`. That is sound only because the host and a script plugin compile the
/// *same* `E` from the same source tree with the same toolchain, so the element
/// layouts are identical. The registry carries the host's
/// [`size`](Self::size)/[`align`](Self::align) so that assumption is *checked*
/// where a declaration carries a layout claim (access resolution) and at first
/// runtime touch ([`EventIds::resolve`](crate::ctx::EventIds)), instead of
/// being silently trusted - the same handshake the resource seam makes (see
/// [`ResourceAccessor`](super::ResourceAccessor)).
#[derive(Clone, Copy, Debug)]
pub struct EventAccessor {
    type_id: TypeId,
    size: usize,
    align: usize,
    read: EventReadFn,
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

    /// The host-instantiated stream reader.
    pub fn read_fn(&self) -> EventReadFn {
        self.read
    }
}

/// Read `E`'s front buffer through a shared world view, so this is equally valid
/// from an exclusive context and inside a declared parallel window.
/// Monomorphized wherever [`EventAccessRegistry::register`] is called -
/// the host - so the `TypeId::of::<E>()` that reaches the event map is the
/// host's.
///
/// # Safety
///
/// See [`EventReadFn`].
unsafe extern "C" fn read_event_stream<E: Event>(
    world: *const c_void,
    out_len: *mut usize,
) -> Option<NonNull<u8>> {
    // SAFETY: the caller guarantees `world` addresses one live `World`.
    // SAFETY: the caller guarantees no mutable reference to this stream is live;
    // the shared world and `Events` borrows preserve stream-level aliasing.
    let (ptr, len) = unsafe {
        let world = &*world.cast::<World>();
        WorldAccess::from_shared(world)
            .events()
            .read_queue::<E>()
            .map(|slice| (NonNull::from(&*slice).cast::<u8>(), slice.len()))
    }?;
    // SAFETY: `out_len` addresses one writable `usize` per the contract.
    unsafe { out_len.write(len) };
    Some(ptr)
}

/// The canonical script-facing name of event type `E`: the last `::` segment of
/// its [`type_name`](core::any::type_name)
/// (`acacia_physics3d::events::CollisionEvent3D` -> `"CollisionEvent3D"`).
///
/// The same derivation resources use ([`base_type_name`]), and the **one**
/// derivation both sides run: the host registers under it and a plugin resolves
/// through it, so the key and the lookup cannot drift.
pub fn event_name<E: ?Sized>() -> &'static str {
    base_type_name::<E>()
}

/// A host-supplied allowlist mapping an event's canonical *name* to its host
/// identity and reader ([`EventAccessor`]), so both declared `event_read` names
/// *and* a script's `cx.events::<E>()` resolve through one table.
///
/// The engine keys event queues by [`TypeId`] alone and has no name registry, so
/// the host builds this from the concrete event types it chooses to expose to
/// scripts (a curated set that grows), registering each with
/// [`register`](Self::register). Resolution rejects any event name that is not
/// present, which keeps event access honest: only events the host can actually
/// name resolve, and to their *real* ids - from a plugin exactly as from the
/// host image.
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
    /// the layout is the host's `size_of`/`align_of`, and the reader is
    /// monomorphized in this crate's host copy, so it carries that same host id
    /// inside.
    pub fn register<E: Event>(&mut self) {
        self.by_name.insert(
            event_name::<E>().to_owned(),
            EventAccessor {
                type_id: TypeId::of::<E>(),
                size: core::mem::size_of::<E>(),
                align: core::mem::align_of::<E>(),
                read: read_event_stream::<E>,
            },
        );
    }

    /// Resolve an event `name` to its host identity and reader, or `None` if the
    /// name is not in the allowlist.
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
