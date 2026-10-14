//! Outbound RPC dispatch.
//!
//! `RpcTarget` is the routing primitive for the server-to-client direction.
//! Variants:
//!
//! - `All`: broadcast to every currently-known connection.
//! - `Single(ConnectionId)`: deliver to exactly one connection.
//! - `Owner`: deliver to the `ConnectionId` named by the
//!   `NetworkOwner` component on the supplied entity.
//! - `Others`: deliver to every connection except the entity's owner.
//!
//! The `Owner` and `Others` variants need a `&World` and an `Entity` to
//! resolve `NetworkOwner`. The dispatch helper takes both; pass a
//! placeholder entity (e.g. `Entity::PLACEHOLDER`) only when the target is
//! `All` or `Single`.
//!
//! Authority-side rules: a `ClientRpc` is **server-emitted**. The RPC
//! enforcement layer (see `authority.rs`) only validates incoming
//! `ServerRpc`s -- a server sending an RPC to a non-owner is intentional
//! (otherwise `Others` would be impossible).

use std::marker::PhantomData;

use acacia_ecs::World;

use crate::core::error::NetError;
use crate::core::message::NetMessage;
use crate::core::net::{ConnectionId, NetworkSession};
use crate::core::sender::Sender;

#[cfg(feature = "authority")]
use crate::authority::NetworkOwner;

/// Routing target for a server-emitted `ClientRpc`.
///
/// `Owner` / `Others` resolve through the
/// [`NetworkOwner`](crate::authority::owner::NetworkOwner) component on
/// a game-supplied entity. The `authority` feature must be enabled for
/// those variants to resolve; without it they are accepted by the type
/// system but always evaluate to "no recipients" (see
/// [`resolve_targets`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RpcTarget {
    /// Send to every currently-known connection.
    All,
    /// Send to the connection owning the entity. Resolved through
    /// `NetworkOwner` at dispatch time.
    Owner,
    /// Send to every connection *except* the owner.
    Others,
    /// Send to one specific connection.
    Single(ConnectionId),
    /// Send to this entity's interest subscribers.
    Observers,
}

/// Reason a `send_rpc` could not deliver.
#[derive(Debug, thiserror::Error)]
pub enum RpcDispatchError {
    /// Owner resolution failed: the entity has no `NetworkOwner` component
    /// (or the entity is not alive in this world).
    #[error("RPC target entity has no NetworkOwner")]
    UnknownOwner,
    /// The underlying `Sender::send` returned `NetError::Backpressure` /
    /// `NetError::Transport` / etc. for at least one recipient. The
    /// failures are collected so callers can decide per-conn retry.
    #[error("RPC dispatch had {} transport failure(s)", .0.len())]
    Transport(Vec<(ConnectionId, NetError)>),
    /// The `authority` feature is not enabled but the target requires
    /// owner resolution (`Owner` / `Others`).
    #[error("RpcTarget::Owner/Others requires the 'authority' feature")]
    AuthorityFeatureDisabled,
    #[error("RPC observer routing requires an installed interest tracker")]
    InterestUnavailable,
}

/// Resolve an `RpcTarget` to the set of `ConnectionId`s that should receive
/// the message. Pure function; callers may invoke it without holding a
/// `Sender` to inspect the resulting recipients.
///
/// `entity` is only consulted for `Owner` / `Others`. Pass any value when
/// the target is `All` or `Single`.
pub fn resolve_targets(
    net: &NetworkSession,
    world: &World,
    entity: Option<acacia_core::Entity>,
    target: RpcTarget,
) -> Result<Vec<ConnectionId>, RpcDispatchError> {
    match target {
        RpcTarget::Observers => {
            #[cfg(feature = "interest")]
            {
                let entity = entity.ok_or(RpcDispatchError::InterestUnavailable)?;
                let tracker = world
                    .get_resource::<crate::interest::InterestTracker>()
                    .ok_or(RpcDispatchError::InterestUnavailable)?;
                Ok(net
                    .connections()
                    .into_iter()
                    .filter(|peer| tracker.client_set(*peer).any(|visible| visible == entity))
                    .collect())
            }
            #[cfg(not(feature = "interest"))]
            {
                Err(RpcDispatchError::InterestUnavailable)
            }
        }
        RpcTarget::All => Ok(net.connections()),
        RpcTarget::Single(conn) => Ok(vec![conn]),
        RpcTarget::Owner => {
            #[cfg(feature = "authority")]
            {
                let entity = entity.ok_or(RpcDispatchError::UnknownOwner)?;
                let owner = world
                    .get_component::<NetworkOwner>(entity)
                    .ok_or(RpcDispatchError::UnknownOwner)?;
                Ok(vec![owner.0])
            }
            #[cfg(not(feature = "authority"))]
            {
                let _ = (world, entity);
                Err(RpcDispatchError::AuthorityFeatureDisabled)
            }
        }
        RpcTarget::Others => {
            #[cfg(feature = "authority")]
            {
                let entity = entity.ok_or(RpcDispatchError::UnknownOwner)?;
                let owner = world
                    .get_component::<NetworkOwner>(entity)
                    .ok_or(RpcDispatchError::UnknownOwner)?;
                let owner_id = owner.0;
                Ok(net
                    .connections()
                    .into_iter()
                    .filter(|c| *c != owner_id)
                    .collect())
            }
            #[cfg(not(feature = "authority"))]
            {
                let _ = (world, entity);
                Err(RpcDispatchError::AuthorityFeatureDisabled)
            }
        }
    }
}

/// Dispatch a `ClientRpc` to its `RpcTarget`. The sender encodes once per
/// recipient (the `Sender::send` API takes ownership of the message); we
/// `Clone` the payload per recipient. If you have a hot path that ships
/// the same RPC to many recipients, prefer `broadcast_rpc` (which uses the
/// transport-level broadcast command for `All`).
///
/// `entity` is consulted only when `target` is `Owner` / `Others`. Pass
/// `None` when the target does not need entity resolution.
pub fn send_rpc<T>(
    net: &NetworkSession,
    world: &World,
    sender: &Sender<T>,
    entity: Option<acacia_core::Entity>,
    target: RpcTarget,
    msg: T,
) -> Result<(), RpcDispatchError>
where
    T: NetMessage + Clone,
{
    // For `All`, route through the transport-level broadcast so we don't
    // re-encode N times.
    if matches!(target, RpcTarget::All) {
        return broadcast_rpc(sender, msg);
    }
    let conns = resolve_targets(net, world, entity, target)?;
    let mut errs = Vec::new();
    for conn in conns {
        if let Err(e) = sender.send(conn, msg.clone()) {
            errs.push((conn, e));
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(RpcDispatchError::Transport(errs))
    }
}

/// Specialized broadcast helper for the `RpcTarget::All` fast path.
///
/// Routes through the transport-level broadcast command (one encode, fan
/// out on the network thread). Used by [`send_rpc`] internally for
/// `RpcTarget::All`; exposed for callers that don't want to thread a
/// `&World` for the resolve path.
pub fn broadcast_rpc<T>(sender: &Sender<T>, msg: T) -> Result<(), RpcDispatchError>
where
    T: NetMessage,
{
    sender
        .broadcast(msg)
        .map_err(|e| RpcDispatchError::Transport(vec![(ConnectionId(0), e)]))
}

/// Typed wrapper that holds a `Sender<T>` and exposes the same API as
/// [`send_rpc`] / [`broadcast_rpc`] as inherent methods. Convenience for
/// systems that have one well-known RPC type and don't want to pass the
/// raw `Sender<T>` around.
///
/// `ClientRpcSender` requires `T: ClientRpcMarker`, refusing non-RPC
/// types at compile time.
pub struct ClientRpcSender<T> {
    sender: Sender<T>,
    _marker: PhantomData<fn(T)>,
}

impl<T> ClientRpcSender<T>
where
    T: NetMessage + crate::rpc::ClientRpcMarker + Clone,
{
    pub fn new(sender: Sender<T>) -> Self {
        Self {
            sender,
            _marker: PhantomData,
        }
    }

    pub fn send_rpc(
        &self,
        net: &NetworkSession,
        world: &World,
        entity: Option<acacia_core::Entity>,
        target: RpcTarget,
        msg: T,
    ) -> Result<(), RpcDispatchError> {
        send_rpc(net, world, &self.sender, entity, target, msg)
    }

    pub fn broadcast(&self, msg: T) -> Result<(), RpcDispatchError> {
        broadcast_rpc(&self.sender, msg)
    }

    /// Borrow the underlying typed `Sender<T>` for non-RPC delivery (e.g.
    /// per-conn manual send). Use sparingly; `send_rpc` is the supported
    /// surface.
    pub fn raw(&self) -> &Sender<T> {
        &self.sender
    }
}

/// Convenience: pull a `Sender<T>` out of an `App`'s resources and wrap
/// it for `send_rpc` usage. Returns `None` when the sender hasn't been
/// registered (caller forgot to call `register_client_rpc` on the
/// `RpcPlugin`).
pub fn client_rpc_sender_for<T>(world: &World) -> Option<ClientRpcSender<T>>
where
    T: NetMessage + crate::rpc::ClientRpcMarker + Clone,
{
    let sender = world
        .get_resource::<Sender<T>>()
        .map(|sender| sender.clone())?;
    Some(ClientRpcSender::new(sender))
}
