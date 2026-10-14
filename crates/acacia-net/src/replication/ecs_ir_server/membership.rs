use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

use acacia_ecs::World;

use crate::core::net::ConnectionId;
#[cfg(feature = "interest")]
use crate::interest::InterestTracker;

use super::super::ecs_ir_wire::EcsIrScriptKey;
use super::super::entity::NetworkEntityId;
use super::current::CurrentScripts;
use super::errors::EcsIrServerError;
use super::ordering::{
    order_script_keys, validate_current_script_dependencies, ScriptDependencyDirection,
};

#[derive(Clone, Copy, Default)]
pub(super) struct ServerEmitWork {
    pub(super) membership_rebuilds: usize,
    pub(super) membership_entity_keys_compared: usize,
    pub(super) membership_script_keys_compared: usize,
    pub(super) fast_path_peers: usize,
    pub(super) peer_membership_keys_walked: usize,
    pub(super) peer_snapshot_candidates_walked: usize,
    pub(super) snapshot_materializations: usize,
}

#[derive(Default)]
pub(super) struct ServerMembershipCache {
    pub(super) node_groups: BTreeMap<NetworkEntityId, BTreeSet<NetworkEntityId>>,
    pub(super) revision: Option<NonZeroU64>,
    pub(super) entities: BTreeSet<NetworkEntityId>,
    pub(super) snapshot_order: Vec<EcsIrScriptKey>,
    pub(super) snapshot_ranks: BTreeMap<EcsIrScriptKey, usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InterestSourceRevision {
    AllEntities,
    #[cfg(feature = "interest")]
    Tracked {
        tracker_instance: u64,
        client_revision: u64,
    },
}

impl InterestSourceRevision {
    pub(super) const fn is_stable(self) -> bool {
        match self {
            Self::AllEntities => true,
            #[cfg(feature = "interest")]
            Self::Tracked {
                tracker_instance,
                client_revision,
            } => tracker_instance != 0 && client_revision != 0,
        }
    }
}

pub(super) struct DesiredPeerMembership {
    pub(super) entities: BTreeSet<NetworkEntityId>,
    pub(super) scripts: BTreeSet<EcsIrScriptKey>,
}

pub(super) fn peer_interest_source(world: &World, peer: ConnectionId) -> InterestSourceRevision {
    #[cfg(feature = "interest")]
    {
        world.get_resource::<InterestTracker>().map_or(
            InterestSourceRevision::AllEntities,
            |tracker| {
                let (tracker_instance, client_revision) =
                    tracker.client_source_token(peer).unwrap_or((0, 0));
                InterestSourceRevision::Tracked {
                    tracker_instance,
                    client_revision,
                }
            },
        )
    }
    #[cfg(not(feature = "interest"))]
    {
        let _ = (world, peer);
        InterestSourceRevision::AllEntities
    }
}

pub(super) fn desired_peer_membership(
    world: &World,
    peer: ConnectionId,
    current: &CurrentScripts,
    interest: InterestSourceRevision,
) -> DesiredPeerMembership {
    #[cfg(not(feature = "interest"))]
    let _ = (world, peer);
    match interest {
        InterestSourceRevision::AllEntities => DesiredPeerMembership {
            entities: current.entities.clone(),
            scripts: current.scripts.keys().copied().collect(),
        },
        #[cfg(feature = "interest")]
        InterestSourceRevision::Tracked { .. } => {
            let tracker = world
                .get_resource::<InterestTracker>()
                .expect("tracked interest source requires an interest tracker");
            let mut entities = BTreeSet::new();
            let mut scripts = BTreeSet::new();
            for local_entity in tracker.client_set(peer) {
                let Some(network_entity) = current.network_entities.get(&local_entity).copied()
                else {
                    continue;
                };
                if let Some(root) = current.group_roots.get(&network_entity) {
                    entities.extend(current.node_groups[root].iter().copied());
                } else {
                    entities.insert(network_entity);
                }
            }
            scripts.extend(
                current
                    .scripts
                    .keys()
                    .filter(|key| entities.contains(&key.entity()))
                    .copied(),
            );
            DesiredPeerMembership { entities, scripts }
        }
    }
}

impl ServerMembershipCache {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn reconcile(
        &mut self,
        current: &CurrentScripts,
        work: &mut ServerEmitWork,
    ) -> Result<NonZeroU64, EcsIrServerError> {
        if let Some(revision) = self.revision {
            work.membership_entity_keys_compared = current.entities.len();
            let entities_match = self.entities == current.entities;
            let scripts_match = self.snapshot_order.len() == current.scripts.len()
                && self.snapshot_ranks.len() == current.scripts.len()
                && current.scripts.keys().zip(self.snapshot_ranks.keys()).all(
                    |(current, cached)| {
                        work.membership_script_keys_compared += 1;
                        current == cached
                    },
                );
            if entities_match && scripts_match && self.node_groups == current.node_groups {
                return Ok(revision);
            }
        }

        let revision = self.revision.map_or(Ok(NonZeroU64::MIN), |revision| {
            revision
                .get()
                .checked_add(1)
                .and_then(NonZeroU64::new)
                .ok_or(EcsIrServerError::MembershipRevisionExhausted)
        })?;
        validate_current_script_dependencies(&current.scripts, &current.dependencies)?;
        let snapshot_order = order_script_keys(
            current.scripts.keys().copied().collect(),
            &current.dependencies,
            ScriptDependencyDirection::PrerequisitesFirst,
        )?;
        let snapshot_ranks = snapshot_order
            .iter()
            .copied()
            .enumerate()
            .map(|(rank, key)| (key, rank))
            .collect();

        self.revision = Some(revision);
        self.entities.clone_from(&current.entities);
        self.node_groups.clone_from(&current.node_groups);
        self.snapshot_order = snapshot_order;
        self.snapshot_ranks = snapshot_ranks;
        work.membership_rebuilds += 1;
        Ok(revision)
    }

    pub(super) fn rank(&self, key: EcsIrScriptKey) -> usize {
        *self
            .snapshot_ranks
            .get(&key)
            .expect("current script membership has a cached dependency rank")
    }
}
