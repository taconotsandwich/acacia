use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use super::{ConnectionAckState, ReplicationAcks};

type MembershipKey = (Entity, ComponentTypeId);

#[derive(Default)]
pub(super) struct RemovalState {
    sent_membership: HashSet<MembershipKey>,
    pending: HashSet<MembershipKey>,
}

impl RemovalState {
    #[cfg(test)]
    pub(super) fn retain_membership(&mut self, membership: &HashSet<MembershipKey>) {
        self.sent_membership.retain(|key| membership.contains(key));
        self.pending.retain(|key| membership.contains(key));
    }

    pub(super) fn forget_entity(&mut self, entity: Entity) {
        self.sent_membership
            .retain(|(sent_entity, _)| *sent_entity != entity);
        self.pending
            .retain(|(removed_entity, _)| *removed_entity != entity);
    }
}

impl ConnectionAckState {
    pub(crate) fn queue_component_removal(&mut self, key: MembershipKey) {
        let was_sent = self.removals.sent_membership.contains(&key);
        self.remove_membership(key);
        if was_sent {
            self.removals.pending.insert(key);
        }
    }

    pub(crate) fn cancel_component_removal(&mut self, key: MembershipKey) {
        self.removals.pending.remove(&key);
    }

    pub(crate) fn component_removal_keys(&self) -> impl Iterator<Item = MembershipKey> + '_ {
        self.removals.pending.iter().copied()
    }

    pub(crate) fn mark_sent(&mut self, key: MembershipKey) {
        self.removals.sent_membership.insert(key);
    }

    pub(crate) fn commit_component_removals(
        &mut self,
        keys: impl IntoIterator<Item = MembershipKey>,
    ) {
        for key in keys {
            self.removals.pending.remove(&key);
            self.removals.sent_membership.remove(&key);
        }
    }
}

impl ReplicationAcks {
    pub(crate) fn queue_component_removal(&mut self, key: MembershipKey) {
        for state in self.by_conn.values_mut() {
            state.queue_component_removal(key);
        }
    }

    pub(crate) fn cancel_component_removal(&mut self, key: MembershipKey) {
        for state in self.by_conn.values_mut() {
            state.cancel_component_removal(key);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/replication/acks/removals/mod.rs"]
mod tests;
