use super::{InterestError, InterestTracker};
use crate::replication::{ReplicationBridgeRole, ReplicationBridgeSession};
use acacia_ecs::World;

pub(crate) fn require_authority(bridge: &ReplicationBridgeSession) -> Result<(), InterestError> {
    if matches!(
        bridge.status().role,
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) {
        Ok(())
    } else {
        Err(InterestError::NotAuthority)
    }
}

/// Scoped access to the world's authoritative interest controls.
pub trait NetworkInterestExt {
    type Access<'a>: std::ops::DerefMut<Target = InterestTracker>
    where
        Self: 'a;
    fn network_interest(&mut self) -> Result<Self::Access<'_>, InterestError>;
}

impl NetworkInterestExt for World {
    type Access<'a> = &'a mut InterestTracker;
    fn network_interest(&mut self) -> Result<Self::Access<'_>, InterestError> {
        let (generation, peers) = {
            let bridge = self
                .get_resource::<ReplicationBridgeSession>()
                .ok_or(InterestError::NotAuthority)?;
            require_authority(&bridge)?;
            (bridge.status().generation, bridge.peers())
        };
        let tracker = self
            .get_resource_mut::<InterestTracker>()
            .ok_or(InterestError::Unavailable)?;
        tracker.synchronize_peers(generation, &peers);
        Ok(tracker)
    }
}

#[cfg(feature = "native-script-replication")]
impl NetworkInterestExt for acacia_script_rs::ScriptCtx<'_> {
    type Access<'a>
        = acacia_ecs::BorrowMut<'a, InterestTracker>
    where
        Self: 'a;
    fn network_interest(&mut self) -> Result<Self::Access<'_>, InterestError> {
        let (generation, peers) = {
            let bridge = self
                .resource::<ReplicationBridgeSession>()
                .ok_or(InterestError::NotAuthority)?;
            require_authority(&bridge)?;
            (bridge.status().generation, bridge.peers())
        };
        let mut tracker = self
            .resource_mut::<InterestTracker>()
            .ok_or(InterestError::Unavailable)?;
        tracker.synchronize_peers(generation, &peers);
        Ok(tracker)
    }
}
