use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;

use crate::core::net::{ConnectionId, NetworkSession};
use crate::replication::entity::{
    NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry, NetworkEntityRegistryDomain,
};
use crate::replication::wire::{
    MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, ReplicationMessage, varint_len,
};

use super::state::ReplicationState;

pub(super) struct IdentitySnapshot {
    pub(super) registry_instance: u64,
    pub(super) replicated_entities: Vec<Entity>,
    network_ids: HashMap<Entity, NetworkEntityId>,
}

impl IdentitySnapshot {
    pub(super) fn network_id(&self, entity: Entity) -> Option<NetworkEntityId> {
        self.network_ids.get(&entity).copied()
    }

    pub(super) fn desired_entities(&self, relevancy: Option<&HashSet<Entity>>) -> HashSet<Entity> {
        self.replicated_entities
            .iter()
            .copied()
            .filter(|entity| relevancy.is_none_or(|set| set.contains(entity)))
            .collect()
    }
}

pub(super) struct ConnectionIdentityPlan {
    previous_by_local: HashMap<Entity, NetworkEntityId>,
    pub(super) leaving: Vec<(NetworkEntityId, Entity)>,
}

impl ConnectionIdentityPlan {
    pub(super) fn is_spawn(&self, entity: Entity, network_id: NetworkEntityId) -> bool {
        self.previous_by_local.get(&entity) != Some(&network_id)
    }
}

#[cfg(test)]
pub(super) fn identity_for_test(
    network_ids: impl IntoIterator<Item = (Entity, NetworkEntityId)>,
) -> IdentitySnapshot {
    let network_ids: HashMap<_, _> = network_ids.into_iter().collect();
    IdentitySnapshot {
        registry_instance: 1,
        replicated_entities: network_ids.keys().copied().collect(),
        network_ids,
    }
}

#[cfg(test)]
pub(super) fn connection_plan_for_test(
    previous: impl IntoIterator<Item = (Entity, NetworkEntityId)>,
) -> ConnectionIdentityPlan {
    ConnectionIdentityPlan {
        previous_by_local: previous.into_iter().collect(),
        leaving: Vec::new(),
    }
}

pub(super) fn prepare(world: &mut World) -> Option<IdentitySnapshot> {
    let registry_instance = world.get_resource::<NetworkEntityRegistry>()?.instance();
    let binding = world
        .get_resource_mut::<NetworkEntityMappings>()
        .ok_or_else(|| "NetworkEntityMappings is missing".to_owned())
        .and_then(|mappings| {
            mappings
                .bind_shared_local_registry(registry_instance)
                .map_err(|error| error.to_string())
        });
    if let Err(error) = binding {
        tracing::error!(
            target: "acacia_net::replication",
            "authoritative network entity registry replacement requires peer reconnect: {error}"
        );
        disconnect_all(world);
        return None;
    }

    let mut replicated_entities: Vec<Entity> = world
        .resource::<ReplicationState>()
        .keys()
        .map(|(entity, _)| entity)
        .collect();
    replicated_entities.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    replicated_entities.dedup();
    let reconcile = world
        .get_resource_mut::<NetworkEntityRegistry>()?
        .reconcile_domain(
            NetworkEntityRegistryDomain::Components,
            replicated_entities.iter().copied(),
        );
    if let Err(error) = reconcile {
        tracing::error!(
            target: "acacia_net::replication",
            "cannot assign authoritative network entity identities: {error}"
        );
        return None;
    }

    let registry = world.resource::<NetworkEntityRegistry>();
    let network_ids = replicated_entities
        .iter()
        .filter_map(|entity| registry.id_for(*entity).map(|id| (*entity, id)))
        .collect();
    Some(IdentitySnapshot {
        registry_instance,
        replicated_entities,
        network_ids,
    })
}

pub(super) fn plan_connection(
    world: &World,
    conn: ConnectionId,
    identity: &IdentitySnapshot,
    desired_entities: &HashSet<Entity>,
    tick: u32,
    max_frame_bytes: usize,
) -> ConnectionIdentityPlan {
    let previous_pairs = world
        .resource::<NetworkEntityMappings>()
        .shared_local_pairs(conn);
    let previous_by_local = previous_pairs
        .iter()
        .map(|(network_id, entity)| (*entity, *network_id))
        .collect();
    let mut leaving: Vec<_> = previous_pairs
        .into_iter()
        .filter(|(network_id, entity)| {
            !desired_entities.contains(entity) || identity.network_id(*entity) != Some(*network_id)
        })
        .collect();
    leaving.sort_unstable_by_key(|(network_id, _)| network_id.get());

    let mut frame_bytes = ReplicationMessage {
        tick,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: Vec::new(),
    }
    .encoded_frame_len();
    let mut retained = 0_usize;
    for (network_id, _) in leaving.iter().take(MAX_STRUCTURAL_ENTITIES_PER_MESSAGE) {
        let next_count = retained + 1;
        let candidate_bytes = frame_bytes
            .saturating_add(network_id.encoded_len())
            .saturating_add(
                varint_len(next_count as u64).saturating_sub(varint_len(retained as u64)),
            );
        if candidate_bytes > max_frame_bytes {
            break;
        }
        frame_bytes = candidate_bytes;
        retained = next_count;
    }
    leaving.truncate(retained);
    ConnectionIdentityPlan {
        previous_by_local,
        leaving,
    }
}

pub(super) fn check_capacity(
    world: &World,
    conn: ConnectionId,
    entering: usize,
    leaving: usize,
) -> Result<(), String> {
    world
        .resource::<NetworkEntityMappings>()
        .check_capacity(conn, entering.saturating_sub(leaving))
        .map_err(|error| error.to_string())
}

pub(super) fn commit(
    world: &mut World,
    registry_instance: u64,
    conn: ConnectionId,
    message: &ReplicationMessage,
    entering: &[(NetworkEntityId, Entity)],
    leaving: &[(NetworkEntityId, Entity)],
) {
    let mappings = world.resource_mut::<NetworkEntityMappings>();
    for (network_id, entity) in leaving {
        if !message.despawns.contains(network_id) {
            continue;
        }
        let removed = mappings
            .remove_shared_local(conn, *network_id)
            .expect("sent shared-local removal must retain its ownership");
        assert_eq!(removed, Some(*entity));
    }
    for (network_id, entity) in entering {
        if !message.spawns.contains(network_id) {
            continue;
        }
        mappings
            .insert_shared_local(registry_instance, conn, *network_id, *entity)
            .expect("sent shared-local insertion must match its preflight");
    }
}

fn disconnect_all(world: &World) {
    let Some(net) = world.get_resource::<NetworkSession>() else {
        return;
    };
    for peer in net.connections() {
        if let Err(error) = net.disconnect(peer) {
            tracing::warn!(
                target: "acacia_net::replication",
                "failed to disconnect {peer:?} after registry replacement: {error}"
            );
        }
    }
}
