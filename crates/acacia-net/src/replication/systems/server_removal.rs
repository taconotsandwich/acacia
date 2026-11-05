use std::collections::{HashMap, HashSet};

use acacia_core::{ComponentTypeId, Entity};

use crate::replication::wire::{
    ComponentRemoval, MAX_COMPONENT_REMOVALS_PER_MESSAGE, ReplicatedTypeId, varint_len,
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
#[path = "../../tests/replication/systems/server_removal/mod.rs"]
mod tests;
