use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::authority::NetworkOwner;
use crate::core::net::ConnectionId;
use crate::replication::{InboundEntityLeaseState, NetworkEntityId, NetworkEntityMappings};

use super::EcsIrClientApplyError;
use super::plan::{EntityTarget, SpawnLeasePlan};

pub(super) fn register_component(world: &mut World) {
    world.register_component::<NetworkOwner>("NetworkOwner");
}

pub(super) struct OwnerPlan {
    pub(super) network_id: NetworkEntityId,
    pub(super) target: EntityTarget,
    pub(super) owner: Option<ConnectionId>,
    previous: Option<ConnectionId>,
}

pub(super) fn prepare_owners(
    world: &World,
    peer: ConnectionId,
    owners: &[crate::replication::EcsIrEntityOwner],
    spawns: &BTreeMap<NetworkEntityId, SpawnLeasePlan>,
) -> Result<Vec<OwnerPlan>, EcsIrClientApplyError> {
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(EcsIrClientApplyError::MissingMappings)?;
    owners
        .iter()
        .map(|owner| {
            let network_id = owner.entity();
            let (target, existing) = match spawns.get(&network_id) {
                Some(lease) => {
                    let existing = lease.entity();
                    (
                        EntityTarget::Spawn {
                            network_id,
                            existing,
                            authored: false,
                        },
                        existing,
                    )
                }
                None => {
                    if mappings.inbound_state(peer, network_id) != Some(InboundEntityLeaseState::Active) {
                        return Err(EcsIrClientApplyError::UnknownNetworkEntity(network_id));
                    }
                    let entity = mappings
                        .resolve(peer, network_id)
                        .ok_or(EcsIrClientApplyError::UnknownNetworkEntity(network_id))?;
                    (EntityTarget::Existing(entity), Some(entity))
                }
            };
            let previous = existing.and_then(|entity| world.get_component::<NetworkOwner>(entity).map(|owner| owner.0));
            Ok(OwnerPlan {
                network_id,
                target,
                owner: owner.owner(),
                previous,
            })
        })
        .collect()
}

pub(super) fn preflight_owner(world: &World, plan: &OwnerPlan) -> Result<(), EcsIrClientApplyError> {
    let existing = match plan.target {
        EntityTarget::Existing(entity) => Some(entity),
        EntityTarget::Spawn { existing, .. } => existing,
    };
    if let Some(entity) = existing
        && (!world.is_alive(entity)
            || world.get_component::<NetworkOwner>(entity).map(|owner| owner.0) != plan.previous)
    {
        return Err(EcsIrClientApplyError::CommitInvariant(
            "ownership changed after preparation",
        ));
    }
    Ok(())
}

pub(super) fn commit_owner(world: &mut World, entity: Entity, owner: Option<ConnectionId>) {
    if let Some(owner) = owner {
        world.add_component(entity, NetworkOwner(owner));
    } else {
        world.remove_component::<NetworkOwner>(entity);
    }
}
