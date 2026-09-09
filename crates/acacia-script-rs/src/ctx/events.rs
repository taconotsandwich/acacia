//! Typed reads of engine event streams, through the host's event-name seam.
//!
//! # Polled, not pushed
//!
//! A script observes events by *asking* for them inside a callback it already
//! implements, not by implementing a ninth lifecycle callback:
//!
//! ```ignore
//! impl Update for Bumper {
//!     fn update(&mut self, cx: &mut ScriptCtx) {
//!         for hit in cx.events::<CollisionEvent3D>().iter() {
//!             if hit.involves(cx.entity()) {
//!                 self.bumps += 1;
//!             }
//!         }
//!     }
//! }
//! ```
//!
//! That is a deliberate boundary decision, not a shortcut. The callback set is
//! the eight the C# model has, pinned bit-for-bit by
//! [`CallbackMask`](acacia_scripting_core::CallbackMask) and by the eight thunk
//! slots in [`ScriptRecord`](crate::registry::records::ScriptRecord), and both sides of that
//! mask are shared with the managed host. Delivering events by polling adds a
//! capability without touching the mask, the record layout's thunk slots, or
//! anything managed - and it costs a script nothing, because an event stream
//! derefs to a plain slice for as long as the script holds it.
//!
//! # Identity, and why this is not `world.read_events`
//!
//! Event queues are keyed by `core::any::TypeId`, and the engine keeps no event
//! *name* registry, so nothing but the seam says which streams a script may
//! observe. Reads therefore go through the same kind of allowlist resources use
//! ([`EventIds`](super::EventIds)): `E`'s canonical name has to resolve, and a
//! declared script's `event_read` clause is checked against the *host* id that
//! resolution issued, before the queue is touched at all.
//!
//! # A borrow, not an address
//!
//! [`EventStream`] holds the stream's live read guard. The batch stays locked
//! for exactly as long as the script keeps the stream, so nothing can push to -
//! or swap - the queue underneath a walk in progress; an attempt raises the
//! borrow cell's designed panic instead. The stream derefs to `[E]`, so `len`,
//! `first`, `iter` and indexing all read like a plain slice.
//!
//! # What a script sees
//!
//! The engine swaps each stream's double buffer once at the top of a frame, so a
//! batch published during one frame is readable throughout the next and gone
//! after it: a script that polls in `update` sees every event exactly once. The
//! read does not drain, so two scripts (or a script and an engine system) reading
//! the same stream both see the whole batch - nobody can consume an event out
//! from under anybody else.

use core::ops::Deref;
use core::slice::Iter;

use acacia_ecs::{Borrow, Event};

use crate::access::{event_name, read_event_stream};

use super::{CtxWorld, ScriptCtx};

/// The batch of `E`s a script sees this frame, held as the stream's live read
/// guard.
///
/// Derefs to `[E]`, and is empty - rather than absent - when the host does not
/// expose `E` or the world has no queue for it, so a script never has to spell
/// the difference between "no events" and "no stream".
pub struct EventStream<'w, E>(Option<Borrow<'w, [E]>>);

impl<E> Deref for EventStream<'_, E> {
    type Target = [E];

    fn deref(&self) -> &[E] {
        self.0.as_deref().unwrap_or(&[])
    }
}

impl<'a, E> IntoIterator for &'a EventStream<'_, E> {
    type Item = &'a E;
    type IntoIter = Iter<'a, E>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl ScriptCtx<'_> {
    /// The event stream for `E` this frame, oldest first. Empty when nothing was
    /// published, when the world has no queue for `E`, or when the host has not
    /// exposed `E` to scripts at all.
    ///
    /// Reading does not consume: every reader of a stream sees the same batch,
    /// and the batch is the one frame's worth the engine's buffer swap made
    /// current. The returned [`EventStream`] keeps the queue read-locked while it
    /// lives, so a walk cannot be invalidated by a concurrent send or swap.
    ///
    /// In a declared-access script, `E` must be declared `event_read`; otherwise
    /// this panics crudely.
    pub fn events<E: Event>(&self) -> EventStream<'_, E> {
        let Some(accessor) = self.seams().events().resolve::<E>() else {
            return EventStream(None);
        };
        if let CtxWorld::Declared(view) = self.world {
            // The gate compares the *host* id the seam issued against the
            // resolved `Access`, which is keyed by host ids too.
            view.require_event_read(accessor.type_id(), event_name::<E>());
        }
        EventStream(read_event_stream::<E>(self.world_access()))
    }
}
