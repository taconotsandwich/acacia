//! Wire types for the replication module.
//!
//! `ReplicationMessage` packs one tick's worth of per-entity, per-component
//! deltas into a single payload. `ReplicationAck` is the client-to-server
//! acknowledgement that advances the per-connection baseline tick.
//!
//! Wire layout (postcard-serialised):
//!
//! ```text
//! ReplicationMessage {
//!     tick:    u32,
//!     spawns:  Vec<NetworkEntityId>,
//!     despawns: Vec<NetworkEntityId>,
//!     removals: Vec<ComponentRemoval>,
//!     entries: Vec<DeltaEntry>,
//! }
//! ComponentRemoval {
//!     entity:  NetworkEntityId,
//!     type_id: u64,
//! }
//! DeltaEntry {
//!     entity:    NetworkEntityId,
//!     type_id:   u64,     // ReplicatedTypeId.raw()
//!     full:      bool,    // true = full snapshot, false = field-mask delta
//!     payload:   Vec<u8>, // either encode_full_into() or encode_delta() output
//! }
//! ReplicationAck { tick: u32 }
//! ```
//!
//! Both messages travel on a single typed `Sender<T>` (`ReplicationMessage`
//! server -> client, `ReplicationAck` client -> server), which keeps the
//! batching benefit (one postcard encode per tick) without needing the
//! `NetworkSession::send_bytes` escape hatch the spec leaves Tentative.

use serde::{Deserialize, Serialize};

use crate::NetMessage;
use crate::replication::entity::NetworkEntityId;

pub const MAX_REPLICATION_ENTRIES_PER_MESSAGE: usize = 65_536;
pub const MAX_COMPONENT_REMOVALS_PER_MESSAGE: usize = 65_536;
pub const MAX_STRUCTURAL_ENTITIES_PER_MESSAGE: usize = 65_536;

/// Returns an unsigned varint's encoded width and must agree with postcard's
/// encoding. Signed values must be zigzagged before calling it.
pub(crate) const fn varint_len(value: u64) -> usize {
    if value == 0 {
        1
    } else {
        (64 - value.leading_zeros()).div_ceil(7) as usize
    }
}

impl NetworkEntityId {
    pub fn encoded_len(&self) -> usize {
        varint_len(self.get())
    }
}

/// Stable, path-hash identifier for a `Replicated` component type. Same
/// derivation as `MessageTypeId` so the same identity guarantees apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct ReplicatedTypeId(pub u64);

impl ReplicatedTypeId {
    pub fn from_path(module_path: &str, type_name: &str) -> Self {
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

/// One per-entity per-component update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaEntry {
    pub entity: NetworkEntityId,
    /// Wire id of the replicated component type.
    pub type_id: u64,
    /// `true` when `payload` is a full snapshot (no baseline available on the
    /// receiver); `false` when `payload` is a field-mask delta.
    pub full: bool,
    /// `encode_full_into` or `encode_delta` output, depending on `full`.
    pub payload: Vec<u8>,
}

impl DeltaEntry {
    pub fn encoded_len(&self) -> usize {
        self.entity
            .encoded_len()
            .saturating_add(varint_len(self.type_id))
            .saturating_add(1)
            .saturating_add(varint_len(self.payload.len() as u64))
            .saturating_add(self.payload.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ComponentRemoval {
    pub entity: NetworkEntityId,
    pub type_id: u64,
}

impl ComponentRemoval {
    pub fn encoded_len(&self) -> usize {
        self.entity
            .encoded_len()
            .saturating_add(varint_len(self.type_id))
    }
}

/// One tick's batch of replication updates. Server -> client.
///
/// W6 INTEGRATION NOTE: this stays a pure replication wire type. The
/// prediction <-> replication bridge ships separately at
/// `prediction::bridge` (gated on
/// `cfg(all(feature = "prediction", feature = "replication"))`). It
/// reads `ReplicationApplied` (the fan-out of this type's applied
/// stream) and synthesizes `ServerSnapshot<S>` from it. Option (b) of
/// the W4.5 integration prompt; see the bridge module for rationale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicationMessage {
    /// Server tick this batch corresponds to.
    pub tick: u32,
    pub spawns: Vec<NetworkEntityId>,
    pub despawns: Vec<NetworkEntityId>,
    pub removals: Vec<ComponentRemoval>,
    /// Per-entity per-component deltas (or full snapshots when the receiver
    /// has no baseline yet).
    pub entries: Vec<DeltaEntry>,
}

impl ReplicationMessage {
    pub fn encoded_payload_len(&self) -> usize {
        let size = varint_len(u64::from(self.tick))
            .saturating_add(varint_len(self.spawns.len() as u64))
            .saturating_add(varint_len(self.despawns.len() as u64))
            .saturating_add(varint_len(self.removals.len() as u64))
            .saturating_add(varint_len(self.entries.len() as u64));
        let size = self
            .spawns
            .iter()
            .chain(&self.despawns)
            .fold(size, |size, entity| {
                size.saturating_add(entity.encoded_len())
            });
        let size = self.removals.iter().fold(size, |size, removal| {
            size.saturating_add(removal.encoded_len())
        });
        self.entries
            .iter()
            .fold(size, |size, entry| size.saturating_add(entry.encoded_len()))
    }

    pub fn encoded_frame_len(&self) -> usize {
        crate::core::codec::FRAME_HEADER_BYTES.saturating_add(self.encoded_payload_len())
    }

    pub fn single_entry_frame_len(
        tick: u32,
        entity: NetworkEntityId,
        type_id: u64,
        payload_len: usize,
    ) -> usize {
        crate::core::codec::FRAME_HEADER_BYTES
            .saturating_add(varint_len(u64::from(tick)))
            .saturating_add(varint_len(0).saturating_mul(3))
            .saturating_add(varint_len(1))
            .saturating_add(entity.encoded_len())
            .saturating_add(varint_len(type_id))
            .saturating_add(1)
            .saturating_add(varint_len(payload_len as u64))
            .saturating_add(payload_len)
    }
}

impl NetMessage for ReplicationMessage {
    const COMPRESS: bool = false;

    fn type_id() -> crate::MessageTypeId {
        crate::MessageTypeId::from_path("acacia_net::replication::wire", "ReplicationMessage")
    }

    fn type_name() -> &'static str {
        "ReplicationMessage"
    }
}

/// Client -> server: acknowledges that all server ticks up to and including
/// `tick` have been applied locally. Server uses this to advance the
/// per-connection baseline and drop the now-redundant snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicationAck {
    pub tick: u32,
}

impl NetMessage for ReplicationAck {
    const COMPRESS: bool = false;

    fn type_id() -> crate::MessageTypeId {
        crate::MessageTypeId::from_path("acacia_net::replication::wire", "ReplicationAck")
    }

    fn type_name() -> &'static str {
        "ReplicationAck"
    }
}

#[cfg(test)]
#[path = "../tests/replication/wire/mod.rs"]
mod tests;
