use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::authority::NetworkOwner;
use crate::core::net::ConnectionId;
use crate::replication::{
    InboundEntityDomain, InboundEntityLeaseState, NetworkEntityId, NetworkEntityMappings,
};

use super::EcsIrClientApplyError;
use super::plan::{EntityTarget, SpawnLeasePlan};

#[derive(Clone, Copy, Debug, Eq, PartialEq, acacia_ecs::Component)]
struct OwnerLease {
    peer: ConnectionId,
    previous: Option<ConnectionId>,
}

pub(super) fn register_components(world: &mut World) {
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<OwnerLease>("NetworkOwnerLease");
}

pub(super) struct OwnerPlan {
    pub(super) network_id: NetworkEntityId,
    pub(super) target: EntityTarget,
    pub(super) owner: Option<ConnectionId>,
    previous: Option<ConnectionId>,
    lease: Option<OwnerLease>,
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
                    let existing = match lease {
                        SpawnLeasePlan::NewPhysical => None,
                        SpawnLeasePlan::Asset(entity)
                        | SpawnLeasePlan::Reserved(entity)
                        | SpawnLeasePlan::ExistingPhysical(entity) => Some(*entity),
                    };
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
                    if mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr)?
                        != Some(InboundEntityLeaseState::Active)
                    {
                        return Err(EcsIrClientApplyError::UnknownNetworkEntity(network_id));
                    }
                    let entity = mappings
                        .resolve_inbound(peer, network_id)?
                        .ok_or(EcsIrClientApplyError::UnknownNetworkEntity(network_id))?;
                    (EntityTarget::Existing(entity), Some(entity))
                }
            };
            let previous = existing.and_then(|entity| {
                world
                    .get_component::<NetworkOwner>(entity)
                    .map(|owner| owner.0)
            });
            let lease = existing.and_then(|entity| {
                world
                    .get_component::<OwnerLease>(entity)
                    .map(|lease| *lease)
            });
            if lease.is_some_and(|lease| lease.peer != peer) {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "ownership belongs to another authority",
                ));
            }
            Ok(OwnerPlan {
                network_id,
                target,
                owner: owner.owner(),
                previous,
                lease,
            })
        })
        .collect()
}

pub(super) fn preflight_owner(
    world: &World,
    plan: &OwnerPlan,
) -> Result<(), EcsIrClientApplyError> {
    let existing = match plan.target {
        EntityTarget::Existing(entity) => Some(entity),
        EntityTarget::Spawn { existing, .. } => existing,
    };
    if let Some(entity) = existing {
        if !world.is_alive(entity)
            || world
                .get_component::<NetworkOwner>(entity)
                .map(|owner| owner.0)
                != plan.previous
            || world
                .get_component::<OwnerLease>(entity)
                .map(|lease| *lease)
                != plan.lease
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "ownership changed after preparation",
            ));
        }
    }
    Ok(())
}

pub(super) fn commit_owner(world: &mut World, peer: ConnectionId, entity: Entity, plan: OwnerPlan) {
    if plan.lease.is_none() {
        world.add_component(
            entity,
            OwnerLease {
                peer,
                previous: plan.previous,
            },
        );
    }
    set_owner(world, entity, plan.owner);
}

pub(super) fn restore_owner(world: &mut World, peer: ConnectionId, entity: Entity) {
    let Some(lease) = world
        .get_component::<OwnerLease>(entity)
        .map(|lease| *lease)
        .filter(|lease| lease.peer == peer)
    else {
        return;
    };
    world.remove_component::<OwnerLease>(entity);
    set_owner(world, entity, lease.previous);
}

fn set_owner(world: &mut World, entity: Entity, owner: Option<ConnectionId>) {
    if let Some(owner) = owner {
        world.add_component(entity, NetworkOwner(owner));
    } else {
        world.remove_component::<NetworkOwner>(entity);
    }
}
