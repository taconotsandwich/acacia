//! Typed reads and sends of engine event streams, through the host's
//! event-name seam.
//!
//! # Polled, not pushed
//!
//! A script observes events by *asking* for them inside a callback it already
//! implements, not by implementing a ninth lifecycle callback:
//!
//! ```ignore
//! impl Update for Bumper {
//!     fn update(&mut self, cx: &mut ScriptCtx) {
//!         for hit in Events::read::<CollisionEvent3D>(cx).iter() {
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
//! observe or publish. Reads and sends therefore go through the same kind of
//! allowlist resources use ([`EventIds`](super::EventIds)): `E`'s canonical name
//! has to resolve, and a declared script's `event_read` clause is checked
//! against the *host* id that resolution issued, before the queue is touched at
//! all.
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
//!
//! # Sending
//!
//! [`Events::send`] writes into the same ECS queue an engine system's
//! `EventWriter` does, so the event is read by scripts and systems alike after
//! the next buffer swap. There is no `event_write` access axis: a send is an
//! unscheduled write to a queue other declared scripts may be reading
//! concurrently, so a declared script sends only from its exclusive lifecycle
//! callbacks.

use core::ops::Deref;
use core::slice::Iter;

use acacia_ecs::{Borrow, Entity, Event};
use acacia_scripting_core::StatusCode;

use crate::access::{event_name, read_event_stream, read_targeted_event_stream, send_event, send_targeted_event};

use super::violation::EVENT_SEND_GUIDANCE;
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

/// Engine event streams as a script reaches them: [`read`](Self::read) and
/// [`read_for`](Self::read_for) read this frame's batch, and
/// [`send`](Self::send) and [`send_to`](Self::send_to) publish into next
/// frame's.
///
/// Events sent from Rust scripts stay in the native ECS event queue and do not
/// reach C# scripts' `Events.Read` or `Events.ReadFor` (nor do events sent from
/// C# reach Rust); engine events cross languages through the engine event
/// dispatcher.
pub struct Events;

impl Events {
    /// The broadcast event stream for `E` this frame, oldest first. Empty when
    /// nothing was published, when the world has no queue for `E`, or when the
    /// host has not exposed `E` to scripts at all.
    ///
    /// Reading does not consume: every reader of a stream sees the same batch,
    /// and the batch is the one frame's worth the engine's buffer swap made
    /// current. The returned [`EventStream`] keeps the queue read-locked while it
    /// lives, so a walk cannot be invalidated by a concurrent send or swap.
    ///
    /// In a declared-access script, `E` must be declared `event_read`; otherwise
    /// this panics crudely.
    pub fn read<'a, E: Event>(ctx: &'a ScriptCtx<'_>) -> EventStream<'a, E> {
        let Some(accessor) = ctx.seams().events().resolve::<E>() else {
            return EventStream(None);
        };
        if let CtxWorld::Declared(view) = ctx.world {
            // The gate compares the *host* id the seam issued against the
            // resolved `Access`, which is keyed by host ids too.
            view.require_event_read(accessor.type_id(), event_name::<E>());
        }
        EventStream(read_event_stream::<E>(ctx.world_access()))
    }

    /// The event stream of `E` targeted at `target` this frame, oldest first,
    /// following the same double-buffer timing and non-consuming read semantics
    /// as [`read`](Self::read). Empty when `target` is not alive, received no
    /// targeted events, the world has no queue for `E`, or the host has not
    /// exposed `E`.
    ///
    /// A despawned entity's targeted queue is dropped with it, so a reused
    /// entity index never sees events sent to the entity that held that slot
    /// before. Events sent from C# scripts via `Events.SendTo` do not cross
    /// into this stream.
    ///
    /// In a declared-access script, `E` must be declared `event_read`, as for
    /// [`read`](Self::read).
    pub fn read_for<'a, E: Event>(ctx: &'a ScriptCtx<'_>, target: Entity) -> EventStream<'a, E> {
        let Some(accessor) = ctx.seams().events().resolve::<E>() else {
            return EventStream(None);
        };
        if let CtxWorld::Declared(view) = ctx.world {
            view.require_event_read(accessor.type_id(), event_name::<E>());
        }
        if !ctx.world_access().world().is_alive(target) {
            return EventStream(None);
        }
        EventStream(read_targeted_event_stream::<E>(ctx.world_access(), target))
    }

    /// Publish `event` on `E`'s broadcast stream, readable by every script and
    /// system after the next frame's buffer swap. Answers whether the event was
    /// queued: `false` when the host has not exposed `E` to scripts or the world
    /// has no queue for it. Events published here stay in the native ECS queue
    /// and do not cross into C# scripts.
    ///
    /// Sending needs world-exclusive script access: a declared-access script
    /// sends from its exclusive lifecycle callbacks, and a send from its
    /// parallel callbacks raises the designed structural violation.
    pub fn send<E: Event>(ctx: &mut ScriptCtx<'_>, event: E) -> bool {
        if ctx.seams().events().resolve::<E>().is_none() {
            return false;
        }
        if let Some(view) = ctx.declared_view() {
            view.structural_violation("Events::send", EVENT_SEND_GUIDANCE);
        }
        send_event(ctx.world_access(), event)
    }

    /// Publish `event` targeted at `target`, readable via
    /// [`read_for`](Self::read_for) after the next frame's buffer swap (and not
    /// via broadcast [`read`](Self::read)). Returns [`StatusCode::EntityDead`]
    /// when `target` is not alive, and [`StatusCode::NotReady`] when the host
    /// has not exposed `E` or the world has no queue for it. Events published
    /// here stay in the native ECS queue and do not cross into C# scripts.
    ///
    /// Runs wherever [`send`](Self::send) runs: declared-access parallel
    /// callbacks raise the designed structural violation.
    pub fn send_to<E: Event>(ctx: &mut ScriptCtx<'_>, target: Entity, event: E) -> Result<(), StatusCode> {
        if ctx.seams().events().resolve::<E>().is_none() {
            return Err(StatusCode::NotReady);
        }
        if let Some(view) = ctx.declared_view() {
            view.structural_violation("Events::send_to", EVENT_SEND_GUIDANCE);
        }
        if !ctx.world_access().world().is_alive(target) {
            return Err(StatusCode::EntityDead);
        }
        if send_targeted_event(ctx.world_access(), target, event) {
            Ok(())
        } else {
            Err(StatusCode::NotReady)
        }
    }
}
