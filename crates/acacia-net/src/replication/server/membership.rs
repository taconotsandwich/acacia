use std::collections::BTreeSet;
use std::num::NonZeroU64;

use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::interest::InterestTracker;

use super::super::entity::{NetworkEntityId, NetworkEntityRegistry};
use super::super::wire::NetworkScriptKey;
use super::current::CurrentScripts;
use super::errors::ServerReplicationError;

#[derive(Clone, Copy, Default)]
pub(super) struct ServerEmitWork {
    /// Scripts that were attached or removed.
    pub(super) script_changes: usize,
    /// Scripts of the managed store that were compared with the kept ones.
    pub(super) managed_scripts_compared: usize,
    /// Kept holders of a component that were looked up one by one.
    pub(super) column_holders_walked: usize,
    /// Nodes whose role was looked up in the nodes above them.
    pub(super) node_roles_walked: usize,
    pub(super) membership_changes: usize,
    pub(super) fast_path_peers: usize,
    pub(super) peer_membership_keys_walked: usize,
    pub(super) peer_snapshot_candidates_walked: usize,
    pub(super) snapshot_materializations: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InterestSourceRevision {
    AllEntities,
    Tracked {
        tracker_instance: u64,
        client_revision: u64,
    },
}

impl InterestSourceRevision {
    pub(super) const fn is_stable(self) -> bool {
        match self {
            Self::AllEntities => true,
            Self::Tracked {
                tracker_instance,
                client_revision,
            } => tracker_instance != 0 && client_revision != 0,
        }
    }
}

pub(super) struct DesiredPeerMembership {
    pub(super) entities: BTreeSet<NetworkEntityId>,
    pub(super) scripts: BTreeSet<NetworkScriptKey>,
}

pub(super) fn peer_interest_source(world: &World, peer: ConnectionId) -> InterestSourceRevision {
    world
        .get_resource::<InterestTracker>()
        .map_or(InterestSourceRevision::AllEntities, |tracker| {
            let (tracker_instance, client_revision) = tracker.client_source_token(peer).unwrap_or((0, 0));
            InterestSourceRevision::Tracked {
                tracker_instance,
                client_revision,
            }
        })
}

pub(super) fn desired_peer_membership(
    world: &World,
    peer: ConnectionId,
    current: &CurrentScripts,
    interest: InterestSourceRevision,
) -> DesiredPeerMembership {
    match interest {
        InterestSourceRevision::AllEntities => DesiredPeerMembership {
            entities: current.entities.keys().copied().collect(),
            scripts: current.scripts.keys().copied().collect(),
        },
        InterestSourceRevision::Tracked { .. } => {
            let tracker = world
                .get_resource::<InterestTracker>()
                .expect("tracked interest source requires an interest tracker");
            let registry = world.resource::<NetworkEntityRegistry>();
            let mut entities = BTreeSet::new();
            for local_entity in tracker.client_set(peer) {
                let Some(network_entity) = registry.id_for(local_entity) else {
                    continue;
                };
                if let Some(root) = current.entities[&network_entity].group {
                    entities.extend(current.node_groups[&root].iter().copied());
                } else {
                    entities.insert(network_entity);
                }
            }
            let scripts = current
                .scripts
                .keys()
                .filter(|key| entities.contains(&key.entity()))
                .copied()
                .collect();
            DesiredPeerMembership { entities, scripts }
        }
    }
}

/// The number of the membership that follows `revision`.
pub(super) fn next_membership(revision: Option<NonZeroU64>) -> Result<NonZeroU64, ServerReplicationError> {
    revision.map_or(Ok(NonZeroU64::MIN), |revision| {
        revision
            .checked_add(1)
            .ok_or(ServerReplicationError::MembershipRevisionExhausted)
    })
}
