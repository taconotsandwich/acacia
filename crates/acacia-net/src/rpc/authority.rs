//! Authority enforcement for received `ServerRpc`s.
//!
//! Per the spec: when a client sends a `ServerRpc` for an entity they
//! don't own, the server must drop the message and log a warning. This
//! module exposes the helper functions a user system invokes inside its
//! `NetInbox<T>` drain loop:
//!
//! ```ignore
//! for incoming in inbox.drain() {
//!     if !rpc::enforce_owner(&world, incoming.from, target_entity) {
//!         continue;
//!     }
//!     // safe to act on incoming.message here
//! }
//! ```
//!
//! The helper is *not* run as an automatic exclusive system because the
//! RPC's "target entity" is game-specific (often a field on the message
//! payload, sometimes implicit from session state). Wiring an automatic
//! filter would force users to encode the entity in a uniform shape;
//! exposing a tiny pure check is cheaper and keeps the RPC layer a thin
//! layer over `NetMessage`.

use acacia_ecs::World;

use crate::authority::NetworkOwner;
use crate::core::net::ConnectionId;

/// Outcome of [`validate_server_rpc`]. Useful when the caller wants to
/// branch on the reason; most users only need [`enforce_owner`] which
/// returns a `bool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerRpcDropReason {
    /// The entity has no `NetworkOwner` component (or isn't alive).
    UnknownOwner,
    /// The owner exists but is a different `ConnectionId`.
    OwnerMismatch {
        actual: ConnectionId,
        sender: ConnectionId,
    },
}

/// Verify that `sender` owns `entity`. Returns `Ok(())` when the
/// `NetworkOwner` on `entity` matches `sender`, otherwise a typed reason
/// the caller can introspect.
///
/// Does **not** emit a `tracing::warn!`; use [`enforce_owner`] when you
/// want the warning + drop semantics in one call.
pub fn validate_server_rpc(
    world: &World,
    sender: ConnectionId,
    entity: acacia_core::Entity,
) -> Result<(), ServerRpcDropReason> {
    match world.get_component::<NetworkOwner>(entity) {
        Some(owner) if owner.0 == sender => Ok(()),
        Some(owner) => Err(ServerRpcDropReason::OwnerMismatch {
            actual: owner.0,
            sender,
        }),
        None => Err(ServerRpcDropReason::UnknownOwner),
    }
}

/// Validate that `sender` is the `NetworkOwner` of `entity`, logging a
/// warning and returning `false` on mismatch.
///
/// The warning carries the sender, claimed entity, and (when known) the
/// actual owner so log scrapers can correlate cheats. The target of the
/// log entry is `acacia_net::rpc` so it can be filtered.
pub fn enforce_owner(world: &World, sender: ConnectionId, entity: acacia_core::Entity) -> bool {
    match validate_server_rpc(world, sender, entity) {
        Ok(()) => true,
        Err(ServerRpcDropReason::UnknownOwner) => {
            tracing::warn!(
                target: "acacia_net::rpc",
                ?sender,
                ?entity,
                "dropped ServerRpc: target entity has no NetworkOwner"
            );
            false
        }
        Err(ServerRpcDropReason::OwnerMismatch { actual, sender }) => {
            tracing::warn!(
                target: "acacia_net::rpc",
                ?sender,
                ?entity,
                ?actual,
                "dropped ServerRpc: sender does not own target entity"
            );
            false
        }
    }
}
