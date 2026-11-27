use acacia_core::Entity;
use acacia_ecs::World;

#[cfg(feature = "script-bridge")]
use super::ScriptRpcInbox;
use super::{RpcTarget, ScriptRpcDirection, ScriptRpcError};
use crate::core::net::ConnectionId;
use crate::replication::{
    EcsIrReplicationStatus, NetworkIdentity, ReplicationBridgeRole, ReplicationBridgeSession,
    network_identity,
};

pub(crate) struct SendState<'a> {
    pub bridge: &'a ReplicationBridgeSession,
    pub status: Option<acacia_ecs::Borrow<'a, EcsIrReplicationStatus>>,
    pub identity: Option<NetworkIdentity>,
    #[cfg(feature = "interest")]
    pub interest: Option<acacia_ecs::Borrow<'a, crate::interest::InterestTracker>>,
}

impl<'a> SendState<'a> {
    pub(crate) fn from_world(
        world: &'a World,
        bridge: &'a ReplicationBridgeSession,
        entity: Entity,
    ) -> Self {
        Self {
            bridge,
            status: world.get_resource::<EcsIrReplicationStatus>(),
            identity: network_identity(world, entity),
            #[cfg(feature = "interest")]
            interest: world.get_resource::<crate::interest::InterestTracker>(),
        }
    }

    pub(crate) fn peer_ready(&self, peer: ConnectionId) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| status.current_peer_ready(self.bridge, peer))
    }

    pub(crate) fn entity_visible(&self, peer: ConnectionId, entity: Entity) -> bool {
        #[cfg(feature = "interest")]
        {
            self.interest
                .as_ref()
                .is_none_or(|tracker| tracker.client_set(peer).any(|visible| visible == entity))
        }
        #[cfg(not(feature = "interest"))]
        {
            let _ = (peer, entity);
            true
        }
    }

    pub(crate) fn still_targeted(
        &self,
        peer: ConnectionId,
        entity: Entity,
        target: Option<RpcTarget>,
    ) -> bool {
        match target {
            None | Some(RpcTarget::All | RpcTarget::Single(_)) => true,
            Some(RpcTarget::Owner) => self
                .identity
                .is_some_and(|identity| identity.owner == Some(peer)),
            Some(RpcTarget::Others) => self
                .identity
                .is_some_and(|identity| identity.owner != Some(peer)),
            Some(RpcTarget::Observers) => {
                #[cfg(feature = "interest")]
                {
                    self.interest.as_ref().is_some_and(|tracker| {
                        tracker.client_set(peer).any(|visible| visible == entity)
                    })
                }
                #[cfg(not(feature = "interest"))]
                {
                    let _ = (peer, entity);
                    false
                }
            }
        }
    }

    pub(crate) fn recipients(
        &self,
        entity: Entity,
        method: super::ScriptRpcMethod,
        target: Option<RpcTarget>,
    ) -> Result<Vec<ConnectionId>, ScriptRpcError> {
        let session = self.bridge.status();
        validate_direction(session.role, method.direction, target)?;
        if method.predict
            && (session.local_client_id.is_none()
                || self
                    .identity
                    .is_none_or(|identity| identity.owner != session.local_client_id))
        {
            return Err(ScriptRpcError::NotOwner);
        }
        let identity = self.identity.ok_or(ScriptRpcError::UnknownEntity)?;
        let peers = self.bridge.peers();
        let single = match target {
            None => Some(
                *peers
                    .first()
                    .filter(|_| peers.len() == 1)
                    .ok_or(ScriptRpcError::PeerNotReady)?,
            ),
            Some(RpcTarget::Single(peer)) => Some(peer),
            Some(RpcTarget::Owner) => Some(identity.owner.ok_or(ScriptRpcError::NotOwner)?),
            _ => None,
        };
        if let Some(peer) = single {
            if !self.peer_ready(peer) {
                return Err(ScriptRpcError::PeerNotReady);
            }
            if target.is_some() && !self.entity_visible(peer, entity) {
                return Err(ScriptRpcError::EntityNotVisible);
            }
            Ok(vec![peer])
        } else {
            Ok(peers
                .into_iter()
                .filter(|peer| {
                    self.peer_ready(*peer)
                        && self.entity_visible(*peer, entity)
                        && self.still_targeted(*peer, entity, target)
                })
                .collect())
        }
    }
}

#[cfg(feature = "script-bridge")]
pub(crate) fn preflight(
    world: &World,
    entity: Entity,
    method: u64,
    target: Option<RpcTarget>,
) -> Result<u64, ScriptRpcError> {
    let bridge = world
        .get_resource::<ReplicationBridgeSession>()
        .ok_or(ScriptRpcError::PeerNotReady)?;
    let method = world
        .get_resource::<ScriptRpcInbox>()
        .and_then(|inbox| inbox.method(method))
        .ok_or(ScriptRpcError::UnknownMethod)?;
    SendState::from_world(world, &bridge, entity).recipients(entity, method, target)?;
    Ok(bridge.status().generation)
}

fn validate_direction(
    role: ReplicationBridgeRole,
    direction: ScriptRpcDirection,
    target: Option<RpcTarget>,
) -> Result<(), ScriptRpcError> {
    match (role, direction, target) {
        (ReplicationBridgeRole::Client, ScriptRpcDirection::Server, None)
        | (
            ReplicationBridgeRole::Server | ReplicationBridgeRole::Host,
            ScriptRpcDirection::Client,
            Some(_),
        ) => Ok(()),
        _ => Err(ScriptRpcError::WrongDirection),
    }
}
