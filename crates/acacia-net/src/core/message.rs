//! Message types, type IDs, and the inbound surface.
//!
//! IMPLEMENTATION NOTE: This crate uses approach **(b)** for the "immediate
//! event lane" described in the design notes lines 318-333:
//!
//! - `NetIncoming<T>` is **not** an ECS `Event`. Standard ECS events have a
//!   one-frame visibility latency (the design notes): writes during this frame are
//!   not visible to readers until after `world.swap_events()` runs at the
//!   start of the *next* frame.
//! - Replication and prediction need same-tick visibility (a packet arriving
//!   on the network thread before `EarlyUpdate` must be readable in this
//!   frame's `Update` / `LateUpdate`).
//! - We therefore install `Res<NetInbox<T>>` as the inbound surface. Game
//!   systems call `inbox.drain()` to consume packets received this frame.
//!   The `net_drain` system in `EarlyUpdate` fills the inbox; gameplay
//!   systems in `Update` / `LateUpdate` drain it.
//!
//! This deviates from the spec's stated `EventReader<NetIncoming<T>>` API,
//! but the spec explicitly endorses the deviation in its "Latency note"
//! pending ratification of the immediate event lane in the design notes:
//!
//! > "Until the lane is ratified, `NetPlugin` installs `NetIncoming<T>` as a
//! > non-event resource internally."
//!
//! We chose `Res<NetInbox<T>>` over the shim because:
//! - It's honest about the mechanism. Users see `Res<NetInbox<T>>` and know
//!   it isn't an event.
//! - It avoids creating a parallel `EventReader` type that would diverge
//!   from `acacia_ecs::EventReader` in subtle ways.
//! - It compiles today against the actual `acacia-ecs` `Resource` and
//!   `Event` traits with no changes to upstream code.
//!
//! When the immediate event lane lands in the design notes, this module's drain
//! semantics can be swapped to an `EventReader`-shaped shim or to a real
//! immediate-lane event without changing the surrounding plugin API.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use serde::{Deserialize, Serialize};

use crate::core::channel::ChannelKind;
use crate::core::net::ConnectionId;

/// Stable, bit-identical-across-builds identifier for a `NetMessage` type.
///
/// Derived from xxh3-64 of `"{module_path}::{type_name}"`. The `Stable`
/// tier of the spec mandates that this is invariant across builds,
/// optimization levels, and host platforms (5h §Message Types).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct MessageTypeId(pub u64);

impl MessageTypeId {
    /// Construct from a path + name. The derive macro precomputes a hash of
    /// the leaf name at proc-macro time and passes both halves here at the
    /// consumer's `module_path!()` site.
    ///
    /// We use xxh3-64 over `"{module_path}::{type_name}"`. The
    /// pre-computed `_type_name_hash` argument is currently unused (kept
    /// for future ABI), but is plumbed so the macro and core agree on the
    /// hash inputs.
    pub fn from_path(module_path: &str, type_name: &str, _type_name_hash: u64) -> Self {
        let mut input = String::with_capacity(module_path.len() + 2 + type_name.len());
        input.push_str(module_path);
        input.push_str("::");
        input.push_str(type_name);
        Self(xxhash_rust::xxh3::xxh3_64(input.as_bytes()))
    }

    pub fn raw(self) -> u64 {
        self.0
    }
}

/// User-defined networked message type.
///
/// Auto-implemented via `#[derive(NetMessage)]`. The user must also derive
/// `serde::Serialize` and `serde::Deserialize`.
pub trait NetMessage: Serialize + for<'de> Deserialize<'de> + Send + Sync + 'static {
    /// If true, the codec emits this message LZ4-compressed (when the
    /// `compress` feature is enabled).
    const COMPRESS: bool = false;

    fn type_id() -> MessageTypeId;
    fn type_name() -> &'static str;
}

/// A typed inbound message together with the connection it arrived on and
/// the channel it rode.
#[derive(Debug, Clone)]
pub struct NetIncoming<T> {
    pub from: ConnectionId,
    pub channel: ChannelKind,
    pub message: T,
}

/// Per-type inbound buffer.
///
/// Filled by the `net_drain` system in `EarlyUpdate`, drained by game
/// systems in `Update` / `LateUpdate`. The buffer is bounded only by
/// memory; in practice the channel that feeds it is bounded via
/// `flume::bounded` and `NetError::Backpressure`.
///
/// # IMPORTANT: shared-Res semantic
///
/// `NetInbox<T>` is registered as a single `Res<NetInbox<T>>` resource.
/// **All `Res<NetInbox<T>>` accessors drain from the same shared queue.**
/// This is *not* the per-system cursor semantic of `EventReader<E>` — if
/// two systems each call `inbox.drain()` in the same tick, only one of
/// them sees the messages (whichever runs first), and the other gets an
/// empty `Vec`.
///
/// Game convention: exactly one system per message type calls `drain`.
/// If multiple consumers need to observe the same `T`, route through a
/// fanout: have the single drainer push into per-consumer queues, or use
/// `peek_one`/`len` helpers for read-only inspection before the
/// authoritative drain.
///
/// `Clone` is intentionally *not* implemented: the inbox is single-consumer
/// per type. `Sender<T>` is `Clone`; the inbox is not.
pub struct NetInbox<T> {
    queue: Arc<Mutex<VecDeque<NetIncoming<T>>>>,
}

impl<T> NetInbox<T> {
    pub(crate) fn new() -> Self {
        Self {
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// Internal: clone the shared handle for use by the drain system. Not
    /// public so we can't accidentally hand it out as a `Sender`-shaped
    /// thing.
    pub(crate) fn handle(&self) -> Arc<Mutex<VecDeque<NetIncoming<T>>>> {
        self.queue.clone()
    }

    /// Drain all messages currently in the inbox.
    pub fn drain(&self) -> Vec<NetIncoming<T>> {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

    /// Peek the number of pending messages without draining.
    pub fn len(&self) -> usize {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// True when the inbox has no pending messages.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// NetInbox is a Resource: required for `Res<NetInbox<T>>` / `ResMut<NetInbox<T>>`
// in game systems.
impl<T: Send + Sync + 'static> Resource for NetInbox<T> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_type_id_from_path_is_deterministic() {
        let a = MessageTypeId::from_path("foo::bar", "Baz", 0);
        let b = MessageTypeId::from_path("foo::bar", "Baz", 0);
        assert_eq!(a, b);
        // Different inputs produce different ids.
        let c = MessageTypeId::from_path("foo::bar", "Other", 0);
        assert_ne!(a, c);
        let d = MessageTypeId::from_path("foo::qux", "Baz", 0);
        assert_ne!(a, d);
    }

    #[test]
    fn message_type_id_snapshot_locked_value() {
        // Locked snapshot: this exact input must always produce this exact
        // output. If the hash combiner ever changes, this fires.
        let id = MessageTypeId::from_path("acacia_net::core::message", "SnapshotProbe", 0);
        // Computed from xxh3_64("acacia_net::core::message::SnapshotProbe").
        assert_eq!(id.0, 0x7b449b1ab6e5c385_u64);
    }
}
