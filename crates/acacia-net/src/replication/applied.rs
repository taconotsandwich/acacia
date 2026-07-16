//! Client-side fan-out resource for replication messages.
//!
//! # W6 INTEGRATION NOTE: NetInbox<ReplicationMessage> dual-consumer
//!
//! Both `replication::systems::net_apply_client` and
//! `interpolation::systems::net_interp_ingest` want to drain
//! `Res<NetInbox<ReplicationMessage>>`. The inbox is a *single-consumer*
//! queue (see `core/message.rs::NetInbox`); whichever runs first wins and
//! the other silently no-ops on an empty inbox.
//!
//! W6 picks **Option (b)** from the integration prompt: an explicit
//! fan-out layer. Replication is the canonical drainer of the typed
//! inbox; after applying each message it re-publishes a clone into
//! [`ReplicationApplied`]. Interpolation reads from `ReplicationApplied`
//! instead of the inbox when this resource exists, and falls back to
//! draining the inbox when it does not (which is the
//! "interpolation-only client without ReplicationPlugin::client"
//! configuration the existing tests exercise).
//!
//! Why option (b):
//! - It preserves `NetInbox<T>` as a single-consumer-per-type primitive.
//!   No core API widening.
//! - Replication "owns" the typed wire decode (it has the registry of
//!   apply closures); interpolation cleanly observes the *applied*
//!   stream. The data flow is "decode -> apply -> fan-out -> interpolate"
//!   which matches the spec's mental model: replication is authoritative
//!   for component state, interpolation is a cosmetic smoother on top.
//! - Other future consumers (prediction's replication bridge, replays,
//!   debug overlays) can subscribe to the same fan-out without touching
//!   the inbox.
//!
//! The fan-out resource is reset each frame; consumers run in `Update`
//! (after replication's apply in the same phase) and read whatever
//! replication staged this frame. A `clear_replication_applied` system
//! runs in `LateUpdate` to make the buffer empty before the next frame.

use acacia_core::Resource;

use crate::replication::wire::ReplicationMessage;

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
}

/// Per-frame fan-out buffer published by the client-side replication
/// apply system. Consumers (interpolation, prediction bridge, etc.)
/// read this resource read-only and clone what they need.
///
/// Empty at the start of every frame. Populated by
/// `net_apply_client` *after* each message has been applied to ECS
/// state. Cleared in `LateUpdate` by `clear_replication_applied`.
#[derive(Default)]
pub struct ReplicationApplied {
    /// One entry per `ReplicationMessage` drained from the inbox this
    /// frame, in arrival order.
    pub messages: Vec<AppliedMessage>,
}

/// A single applied `ReplicationMessage` along with provenance.
#[derive(Clone, Debug)]
pub struct AppliedMessage {
    pub from: crate::core::net::ConnectionId,
    pub channel: crate::core::channel::ChannelKind,
    pub message: ReplicationMessage,
}

impl ReplicationApplied {
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
        }
    }

    /// True if no messages were applied this frame.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Iterate the applied messages.
    pub fn iter(&self) -> impl Iterator<Item = &AppliedMessage> {
        self.messages.iter()
    }

    /// Drain into a fresh `Vec`. Used by consumers that want to take
    /// ownership rather than borrow.
    ///
    /// NOTE: draining is *not* exclusive between consumers — the
    /// buffer is reset at end of frame, so two consumers calling
    /// `drain` see the same data the first time and an empty buffer
    /// on subsequent calls in the same frame. Prefer `iter` + clone
    /// if multiple consumers may run in the same frame.
    pub fn drain(&mut self) -> Vec<AppliedMessage> {
        drain_vec_preserving_capacity(&mut self.messages)
    }

    pub(crate) fn push(&mut self, m: AppliedMessage) {
        self.messages.push(m);
    }

    pub(crate) fn reset(&mut self) {
        self.messages.clear();
    }
}

impl Resource for ReplicationApplied {}

/// `LateUpdate` system: clear the per-frame fan-out buffer so the next
/// frame starts empty.
pub fn clear_replication_applied(world: &mut acacia_ecs::World) {
    if let Some(applied) = world.get_resource_mut::<ReplicationApplied>() {
        applied.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_preserves_message_capacity() {
        let mut applied = ReplicationApplied::new();
        applied.messages.reserve(4);
        let capacity = applied.messages.capacity();

        applied.push(AppliedMessage {
            from: crate::core::net::ConnectionId(1),
            channel: crate::core::channel::ChannelKind::ReliableOrdered,
            message: ReplicationMessage {
                tick: 1,
                spawns: Vec::new(),
                despawns: Vec::new(),
                removals: Vec::new(),
                entries: Vec::new(),
            },
        });
        let drained = applied.drain();

        assert_eq!(drained.len(), 1);
        assert!(applied.messages.is_empty());
        assert_eq!(applied.messages.capacity(), capacity);
    }
}
