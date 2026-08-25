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
//!         for hit in cx.events::<CollisionEvent3D>() {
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
//! slots in [`ScriptRecord`](crate::abi::ScriptRecord), and both sides of that
//! mask are shared with the managed host. Delivering events by polling adds a
//! capability without touching the mask, the record layout's thunk slots, or
//! anything managed - and it costs a script nothing, because an event stream is a
//! plain slice for the whole frame.
//!
//! # Identity, and why this is not `world.read_events`
//!
//! Event queues are keyed by `core::any::TypeId`, so the cross-dylib landmine that
//! makes plugin-side resource lookups miss applies here identically: a plugin's
//! `TypeId::of::<E>()` is not the host's, and a plugin-side
//! `World::read_events::<E>()` would read back empty forever. Reads therefore go
//! through the same kind of seam resources use
//! ([`EventIds`](super::EventIds)): `E`'s canonical name resolves to a
//! host-instantiated reader, and *that* is what touches the event map.
//!
//! # What a script sees
//!
//! The engine swaps each stream's double buffer once at the top of a frame, so a
//! batch published during one frame is readable throughout the next and gone
//! after it: a script that polls in `update` sees every event exactly once. The
//! read does not drain, so two scripts (or a script and an engine system) reading
//! the same stream both see the whole batch - nobody can consume an event out
//! from under anybody else.

use acacia_ecs::Event;

use crate::access::event_name;

use super::{CtxWorld, ScriptCtx};

impl ScriptCtx {
    /// The event stream for `E` this frame, oldest first. Empty when nothing was
    /// published, when the world has no queue for `E`, or when the host has not
    /// exposed `E` to scripts at all.
    ///
    /// Reading does not consume: every reader of a stream sees the same batch,
    /// and the batch is the one frame's worth the engine's buffer swap made
    /// current.
    ///
    /// In a declared-access script, `E` must be declared `event_read`; otherwise
    /// this panics crudely.
    pub fn events<E: Event>(&self) -> &[E] {
        let Some(accessor) = self.seams().events().resolve::<E>() else {
            return &[];
        };
        if let CtxWorld::Declared(view) = self.world {
            // The gate compares the *host* id the seam issued against the
            // resolved `Access`, which is keyed by host ids too.
            view.require_event_read(accessor.type_id(), event_name::<E>());
        }
        let mut len: usize = 0;
        // SAFETY: the exclusive arm owns the world for `&self`; the declared arm
        // has the read declared (checked above), so the scheduler serializes any
        // writer of `E`'s stream. `world_addr` addresses the one live world
        // either way, `len` is a live local, and the host reader projects exactly
        // `E`'s queue.
        let Some(ptr) = (unsafe { (accessor.read_fn())(self.world_addr(), &mut len) }) else {
            return &[];
        };
        // SAFETY: the reader returns the address of `len` live `E`s in the
        // stream's front buffer (non-null and aligned even when `len == 0`); host
        // and plugin build `E` from the same source, so the layout is identical
        // (see `EventAccessor`). The borrow is tied to `&self`, which the caller's
        // invariant keeps inside the world borrow.
        unsafe { core::slice::from_raw_parts(ptr.as_ptr().cast::<E>(), len) }
    }
}
