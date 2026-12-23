use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::num::NonZeroU64;

use super::super::ecs_ir_wire::{EcsIrScriptKey, EcsIrSnapshotBatch};
use super::super::entity::{MAX_ACTIVE_NETWORK_ENTITIES, NetworkEntityId};
use super::MAX_ECS_IR_SERVER_SCRIPTS;
use super::errors::EcsIrServerError;
use super::membership::InterestSourceRevision;
use super::snapshots::SentScript;

#[derive(Default)]
pub(super) struct PeerBaseline {
    pub(super) initialized: bool,
    pub(super) fully_emitted_membership_revision: Option<NonZeroU64>,
    pub(super) fully_emitted_interest_source: Option<InterestSourceRevision>,
    pub(super) known_entities: BTreeSet<NetworkEntityId>,
    pub(super) owners: BTreeMap<NetworkEntityId, Option<crate::core::net::ConnectionId>>,
    pub(super) scripts: BTreeMap<EcsIrScriptKey, SentScript>,
    pub(super) script_scan_cursor: Option<EcsIrScriptKey>,
    pub(super) next_sequence: Option<NonZeroU64>,
    pub(super) last_retained_sequence: Option<NonZeroU64>,
    pub(super) last_acknowledged_sequence: Option<NonZeroU64>,
}

impl PeerBaseline {
    pub(super) fn sequence(&mut self) -> Result<(NonZeroU64, Option<NonZeroU64>), EcsIrServerError> {
        let sequence = self.next_sequence.unwrap_or(NonZeroU64::MIN);
        let next = sequence.get().checked_add(1).and_then(NonZeroU64::new);
        if self.next_sequence.is_none() && self.last_retained_sequence.is_some() {
            return Err(EcsIrServerError::SequenceExhausted);
        }
        Ok((sequence, next))
    }

    pub(super) fn preflight_retained(
        &self,
        batch: &EcsIrSnapshotBatch,
        script_keys: &[EcsIrScriptKey],
    ) -> Result<(), EcsIrServerError> {
        let removed_entities = batch
            .despawns()
            .iter()
            .filter(|entity| self.known_entities.contains(entity))
            .count();
        let mut added_entities = BTreeSet::new();
        for entity in batch.spawns() {
            if !self.known_entities.contains(entity) {
                added_entities.insert(*entity);
            }
        }
        for key in script_keys {
            if !self.known_entities.contains(&key.entity()) {
                added_entities.insert(key.entity());
            }
        }
        let projected_entities = self
            .known_entities
            .len()
            .checked_sub(removed_entities)
            .and_then(|count| count.checked_add(added_entities.len()))
            .ok_or(EcsIrServerError::CounterOverflow)?;
        if projected_entities > MAX_ACTIVE_NETWORK_ENTITIES {
            return Err(EcsIrServerError::PeerEntityBaselineLimit);
        }

        let despawned = batch.despawns().iter().copied().collect::<HashSet<_>>();
        let removed_scripts = self
            .scripts
            .keys()
            .filter(|key| despawned.contains(&key.entity()) || batch.removed_scripts().binary_search(key).is_ok())
            .count();
        let added_scripts = script_keys.iter().filter(|key| !self.scripts.contains_key(key)).count();
        let projected_scripts = self
            .scripts
            .len()
            .checked_sub(removed_scripts)
            .and_then(|count| count.checked_add(added_scripts))
            .ok_or(EcsIrServerError::CounterOverflow)?;
        if projected_scripts > MAX_ECS_IR_SERVER_SCRIPTS {
            return Err(EcsIrServerError::PeerScriptBaselineLimit);
        }
        Ok(())
    }

    pub(super) fn apply_retained(
        &mut self,
        batch: &EcsIrSnapshotBatch,
        scripts: &[(EcsIrScriptKey, SentScript)],
        scan_cursor_after: Option<EcsIrScriptKey>,
        next_sequence: Option<NonZeroU64>,
    ) {
        let despawned = batch.despawns().iter().copied().collect::<HashSet<_>>();
        for entity in batch.despawns() {
            self.known_entities.remove(entity);
            self.owners.remove(entity);
        }
        self.scripts.retain(|key, _| !despawned.contains(&key.entity()));
        for removal in batch.removed_scripts() {
            self.scripts.remove(removal);
        }
        for entity in batch.spawns() {
            self.known_entities.insert(*entity);
        }
        for owner in batch.owners() {
            self.owners.insert(owner.entity(), owner.owner());
        }
        for (key, sent) in scripts {
            self.known_entities.insert(key.entity());
            self.scripts.insert(*key, *sent);
        }
        if let Some(cursor) = scan_cursor_after {
            self.script_scan_cursor = Some(cursor);
        }
        self.last_retained_sequence = Some(batch.sequence());
        self.next_sequence = next_sequence;
    }
}
