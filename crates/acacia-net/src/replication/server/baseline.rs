use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

use crate::core::net::ConnectionId;

use super::super::entity::{MAX_ACTIVE_NETWORK_ENTITIES, NetworkEntityId};
use super::super::wire::{NetworkScriptKey, SnapshotBatch};
use super::MAX_REPLICATION_SERVER_SCRIPTS;
use super::current::CurrentScripts;
use super::errors::ServerReplicationError;
use super::membership::InterestSourceRevision;
use super::snapshots::SentScript;

#[derive(Default)]
pub(super) struct PeerBaseline {
    pub(super) initialized: bool,
    pub(super) fully_emitted_membership_revision: Option<NonZeroU64>,
    pub(super) fully_emitted_interest_source: Option<InterestSourceRevision>,
    pub(super) known_entities: BTreeSet<NetworkEntityId>,
    pub(super) owners: BTreeMap<NetworkEntityId, Option<ConnectionId>>,
    /// The entity of each script is in `known_entities`.
    pub(super) scripts: BTreeMap<NetworkScriptKey, SentScript>,
    /// The keys in `scripts` that were last sent with an input acknowledgement.
    pub(super) acknowledging: BTreeSet<NetworkScriptKey>,
    pub(super) script_scan_cursor: Option<NetworkScriptKey>,
    pub(super) next_sequence: Option<NonZeroU64>,
    pub(super) last_retained_sequence: Option<NonZeroU64>,
    pub(super) last_acknowledged_sequence: Option<NonZeroU64>,
}

impl PeerBaseline {
    pub(super) fn sequence(&mut self) -> Result<(NonZeroU64, Option<NonZeroU64>), ServerReplicationError> {
        let sequence = self.next_sequence.unwrap_or(NonZeroU64::MIN);
        let next = sequence.get().checked_add(1).and_then(NonZeroU64::new);
        if self.next_sequence.is_none() && self.last_retained_sequence.is_some() {
            return Err(ServerReplicationError::SequenceExhausted);
        }
        Ok((sequence, next))
    }

    pub(super) fn preflight_retained(
        &self,
        batch: &SnapshotBatch,
        script_keys: &[NetworkScriptKey],
    ) -> Result<(), ServerReplicationError> {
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
        let mut added_scripts = 0;
        for key in script_keys.iter().filter(|key| !self.scripts.contains_key(key)) {
            added_scripts += 1;
            if !self.known_entities.contains(&key.entity()) {
                added_entities.insert(key.entity());
            }
        }
        let projected_entities = self
            .known_entities
            .len()
            .checked_sub(removed_entities)
            .and_then(|count| count.checked_add(added_entities.len()))
            .ok_or(ServerReplicationError::CounterOverflow)?;
        if projected_entities > MAX_ACTIVE_NETWORK_ENTITIES {
            return Err(ServerReplicationError::PeerEntityBaselineLimit);
        }

        // A batch never removes a script of an entity that it despawns.
        let removed_scripts = batch
            .despawns()
            .iter()
            .map(|entity| self.scripts.range(NetworkScriptKey::all_of(*entity)).count())
            .sum::<usize>()
            + batch
                .removed_scripts()
                .iter()
                .filter(|key| self.scripts.contains_key(key))
                .count();
        let projected_scripts = self
            .scripts
            .len()
            .checked_sub(removed_scripts)
            .and_then(|count| count.checked_add(added_scripts))
            .ok_or(ServerReplicationError::CounterOverflow)?;
        if projected_scripts > MAX_REPLICATION_SERVER_SCRIPTS {
            return Err(ServerReplicationError::PeerScriptBaselineLimit);
        }
        Ok(())
    }

    pub(super) fn apply_retained(
        &mut self,
        batch: &SnapshotBatch,
        scripts: &[(NetworkScriptKey, SentScript)],
        scan_cursor_after: Option<NetworkScriptKey>,
        next_sequence: Option<NonZeroU64>,
    ) {
        for entity in batch.despawns() {
            self.known_entities.remove(entity);
            self.owners.remove(entity);
            let scripts = self.scripts.range(NetworkScriptKey::all_of(*entity));
            for key in scripts.map(|(key, _)| *key).collect::<Vec<_>>() {
                self.remove_script(key);
            }
        }
        for removal in batch.removed_scripts() {
            self.remove_script(*removal);
        }
        for entity in batch.spawns() {
            self.known_entities.insert(*entity);
        }
        for owner in batch.owners() {
            self.owners.insert(owner.entity(), owner.owner());
        }
        for (key, sent) in scripts {
            if self.scripts.insert(*key, *sent).is_none() {
                self.known_entities.insert(key.entity());
            }
            if sent.input_ack.is_some() {
                self.acknowledging.insert(*key);
            } else {
                self.acknowledging.remove(key);
            }
        }
        if let Some(cursor) = scan_cursor_after {
            self.script_scan_cursor = Some(cursor);
        }
        self.last_retained_sequence = Some(batch.sequence());
        self.next_sequence = next_sequence;
    }

    fn remove_script(&mut self, key: NetworkScriptKey) {
        self.scripts.remove(&key);
        self.acknowledging.remove(&key);
    }

    /// The owners of the entities the client knows that it was not sent yet.
    pub(super) fn missing_owners<'a>(
        &'a self,
        current: &'a CurrentScripts,
    ) -> impl Iterator<Item = (NetworkEntityId, Option<ConnectionId>)> + 'a {
        current
            .unsent_owners
            .iter()
            .filter(|id| self.known_entities.contains(id))
            .map(|id| (*id, current.entities[id].owner))
            .filter(|(id, owner)| self.owners.get(id) != Some(owner))
    }

    /// The scripts of the entities the client knows that it was not sent since
    /// they were attached. It can have one from before that.
    pub(super) fn missing_scripts<'a>(
        &'a self,
        current: &'a CurrentScripts,
    ) -> impl Iterator<Item = NetworkScriptKey> + 'a {
        current
            .unsent_scripts
            .iter()
            .filter(|key| self.known_entities.contains(&key.entity()))
            .filter(|key| {
                let insertion = current.scripts[key].insertion;
                self.scripts.get(key).is_none_or(|sent| sent.insertion != insertion)
            })
            .copied()
    }
}
