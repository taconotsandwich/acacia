use std::collections::{HashMap, HashSet};

use acacia_core::{ComponentTypeId, Entity};

use crate::replication::wire::{
    varint_len, ComponentRemoval, ReplicatedTypeId, MAX_COMPONENT_REMOVALS_PER_MESSAGE,
};

use super::server_identity::{ConnectionIdentityPlan, IdentitySnapshot};

pub(super) struct RemovalPlan {
    pub(super) keys: Vec<(Entity, ComponentTypeId)>,
    pub(super) wire: Vec<ComponentRemoval>,
    pub(super) encoded_bytes: usize,
}

pub(super) fn plan(
    identity: &IdentitySnapshot,
    identity_plan: &ConnectionIdentityPlan,
    desired_entities: &HashSet<Entity>,
    candidates: &[(Entity, ComponentTypeId)],
    wire_ids_by_rust: &HashMap<ComponentTypeId, ReplicatedTypeId>,
    remaining_frame_bytes: usize,
) -> RemovalPlan {
    let mut pairs: Vec<_> = candidates
        .iter()
        .filter_map(|key @ (entity, rust_type_id)| {
            if !desired_entities.contains(entity) {
                return None;
            }
            let network_id = identity.network_id(*entity)?;
            if identity_plan.is_spawn(*entity, network_id) {
                return None;
            }
            let wire_id = wire_ids_by_rust.get(rust_type_id)?;
            Some((
                *key,
                ComponentRemoval {
                    entity: network_id,
                    type_id: wire_id.raw(),
                },
            ))
        })
        .collect();
    pairs.sort_unstable_by_key(|(_, removal)| (removal.entity.get(), removal.type_id));
    let mut encoded_bytes = 0_usize;
    let mut retained = 0_usize;
    for (_, removal) in pairs.iter().take(MAX_COMPONENT_REMOVALS_PER_MESSAGE) {
        let next_count = retained + 1;
        let candidate_bytes = encoded_bytes
            .saturating_add(removal.encoded_len())
            .saturating_add(
                varint_len(next_count as u64).saturating_sub(varint_len(retained as u64)),
            );
        if candidate_bytes > remaining_frame_bytes {
            break;
        }
        encoded_bytes = candidate_bytes;
        retained = next_count;
    }
    pairs.truncate(retained);
    let (keys, wire): (Vec<(Entity, ComponentTypeId)>, Vec<ComponentRemoval>) =
        pairs.into_iter().unzip();
    RemovalPlan {
        keys,
        wire,
        encoded_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replication::systems::server_identity::{
        connection_plan_for_test, identity_for_test,
    };

    fn network_id(value: u64) -> crate::replication::entity::NetworkEntityId {
        crate::replication::entity::NetworkEntityId::new(value).unwrap()
    }

    #[test]
    fn planning_honors_exact_frame_budget_and_defers_logical_leaving() {
        let component = ComponentTypeId(9);
        let logical_leaving = Entity::new(1, 1);
        let first = Entity::new(2, 1);
        let second = Entity::new(3, 1);
        let identities = [
            (logical_leaving, network_id(1)),
            (first, network_id(2)),
            (second, network_id(128)),
        ];
        let identity = identity_for_test(identities);
        let connection = connection_plan_for_test(identities);
        let desired = HashSet::from([first, second]);
        let candidates = [
            (logical_leaving, component),
            (second, component),
            (first, component),
        ];
        let wire_ids = HashMap::from([(component, ReplicatedTypeId(30))]);
        let first_removal = ComponentRemoval {
            entity: network_id(2),
            type_id: 30,
        };
        let second_removal = ComponentRemoval {
            entity: network_id(128),
            type_id: 30,
        };

        let none = plan(
            &identity,
            &connection,
            &desired,
            &candidates,
            &wire_ids,
            first_removal.encoded_len() - 1,
        );
        assert!(none.keys.is_empty());

        let one = plan(
            &identity,
            &connection,
            &desired,
            &candidates,
            &wire_ids,
            first_removal
                .encoded_len()
                .saturating_add(second_removal.encoded_len() - 1),
        );
        assert_eq!(one.keys, vec![(first, component)]);
        assert_eq!(one.wire.len(), 1);
        assert_eq!(one.wire[0].entity, network_id(2));
        assert_eq!(one.encoded_bytes, first_removal.encoded_len());
    }
}
