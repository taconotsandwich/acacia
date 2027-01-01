use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector3};
use acacia_ecs::World;

use super::{InterestError, InterestTracker, NetworkVisibility};
use crate::core::error::NetError;
use crate::core::net::{ConnectionId, SessionRole};
use crate::replication::ReplicationBridgeSession;

pub(crate) fn require_authority(bridge: &ReplicationBridgeSession) -> Result<(), InterestError> {
    if matches!(bridge.status().role, SessionRole::Server | SessionRole::Host) {
        Ok(())
    } else {
        Err(InterestError::NotAuthority)
    }
}

pub(crate) fn world_interest_tracker(
    world: &mut World,
) -> Result<acacia_ecs::MutRef<'_, InterestTracker>, InterestError> {
    let (generation, peers) = {
        let bridge = world
            .get_resource::<ReplicationBridgeSession>()
            .ok_or(InterestError::NotAuthority)?;
        require_authority(&bridge)?;
        (bridge.status().generation, bridge.peers())
    };
    let mut tracker = world
        .get_resource_mut::<InterestTracker>()
        .ok_or(InterestError::Unavailable)?;
    tracker.synchronize_peers(generation, &peers);
    Ok(tracker)
}

#[cfg(feature = "native-script-replication")]
fn script_interest_tracker<'a>(
    ctx: &'a mut acacia_script_host::ctx::ScriptCtx<'_>,
) -> Result<acacia_ecs::BorrowMut<'a, InterestTracker>, InterestError> {
    let (generation, peers) = {
        let bridge = ctx
            .resource::<ReplicationBridgeSession>()
            .ok_or(InterestError::NotAuthority)?;
        require_authority(&bridge)?;
        (bridge.status().generation, bridge.peers())
    };
    let mut tracker = ctx
        .resource_mut::<InterestTracker>()
        .ok_or(InterestError::Unavailable)?;
    tracker.synchronize_peers(generation, &peers);
    Ok(tracker)
}

mod sealed {
    pub trait Sealed {}
}

impl sealed::Sealed for World {}

#[cfg(feature = "native-script-replication")]
impl sealed::Sealed for acacia_script_host::ctx::ScriptCtx<'_> {}

/// Authoritative per-client network interest controls. Only the engine
/// implements them.
pub trait NetworkInterest: sealed::Sealed {
    fn set_view(&mut self, client: ConnectionId, origin: Vector3, radius: f32) -> Result<(), NetError>;
    fn set_explicit(&mut self, client: ConnectionId) -> Result<(), NetError>;
    fn track(&mut self, entity: Entity, position: Vector3, visibility: NetworkVisibility) -> Result<(), NetError>;
    fn untrack(&mut self, entity: Entity) -> Result<(), NetError>;
    fn subscribe(&mut self, client: ConnectionId, entity: Entity, subscribed: bool) -> Result<(), NetError>;
}

impl NetworkInterest for World {
    fn set_view(&mut self, client: ConnectionId, origin: Vector3, radius: f32) -> Result<(), NetError> {
        world_interest_tracker(self)
            .and_then(|mut tracker| tracker.set_view(client, Some((origin.to_glam(), radius))))
            .map_err(InterestError::into_net_error)
    }

    fn set_explicit(&mut self, client: ConnectionId) -> Result<(), NetError> {
        world_interest_tracker(self)
            .and_then(|mut tracker| tracker.set_explicit(client))
            .map_err(InterestError::into_net_error)
    }

    fn track(&mut self, entity: Entity, position: Vector3, visibility: NetworkVisibility) -> Result<(), NetError> {
        world_interest_tracker(self)
            .and_then(|mut tracker| tracker.track(entity, position.to_glam(), visibility))
            .map_err(InterestError::into_net_error)
    }

    fn untrack(&mut self, entity: Entity) -> Result<(), NetError> {
        world_interest_tracker(self)
            .map(|mut tracker| tracker.untrack(entity))
            .map_err(InterestError::into_net_error)
    }

    fn subscribe(&mut self, client: ConnectionId, entity: Entity, subscribed: bool) -> Result<(), NetError> {
        world_interest_tracker(self)
            .and_then(|mut tracker| tracker.subscribe(client, entity, subscribed))
            .map_err(InterestError::into_net_error)
    }
}

#[cfg(feature = "native-script-replication")]
impl NetworkInterest for acacia_script_host::ctx::ScriptCtx<'_> {
    fn set_view(&mut self, client: ConnectionId, origin: Vector3, radius: f32) -> Result<(), NetError> {
        script_interest_tracker(self)
            .and_then(|mut tracker| tracker.set_view(client, Some((origin.to_glam(), radius))))
            .map_err(InterestError::into_net_error)
    }

    fn set_explicit(&mut self, client: ConnectionId) -> Result<(), NetError> {
        script_interest_tracker(self)
            .and_then(|mut tracker| tracker.set_explicit(client))
            .map_err(InterestError::into_net_error)
    }

    fn track(&mut self, entity: Entity, position: Vector3, visibility: NetworkVisibility) -> Result<(), NetError> {
        script_interest_tracker(self)
            .and_then(|mut tracker| tracker.track(entity, position.to_glam(), visibility))
            .map_err(InterestError::into_net_error)
    }

    fn untrack(&mut self, entity: Entity) -> Result<(), NetError> {
        script_interest_tracker(self)
            .map(|mut tracker| tracker.untrack(entity))
            .map_err(InterestError::into_net_error)
    }

    fn subscribe(&mut self, client: ConnectionId, entity: Entity, subscribed: bool) -> Result<(), NetError> {
        script_interest_tracker(self)
            .and_then(|mut tracker| tracker.subscribe(client, entity, subscribed))
            .map_err(InterestError::into_net_error)
    }
}
