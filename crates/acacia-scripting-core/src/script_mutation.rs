use std::collections::HashSet;

use acacia_core::Resource;

use crate::script_packet::wire::{OwnerKey, OwnerKind};

pub const DEFAULT_SCRIPT_MUTATION_CAPACITY: usize = 4_096;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ScriptFieldMutation {
    pub owner: OwnerKey,
    pub field_id: u32,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScriptMutationBatch {
    pub full_resync_required: bool,
    pub owner_resyncs: Vec<OwnerKey>,
    pub fields: Vec<ScriptFieldMutation>,
}

impl ScriptMutationBatch {
    pub fn is_empty(&self) -> bool {
        !self.full_resync_required && self.owner_resyncs.is_empty() && self.fields.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptMutationRecordOutcome {
    Recorded,
    Coalesced,
    FullResyncRequired,
}

pub struct ScriptMutationJournal {
    capacity: usize,
    full_resync_required: bool,
    owner_resyncs: HashSet<OwnerKey>,
    fields: HashSet<ScriptFieldMutation>,
}

impl Default for ScriptMutationJournal {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_SCRIPT_MUTATION_CAPACITY)
    }
}

impl Resource for ScriptMutationJournal {}

impl ScriptMutationJournal {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            full_resync_required: false,
            owner_resyncs: HashSet::new(),
            fields: HashSet::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        if self.full_resync_required {
            1
        } else {
            self.owner_resyncs.len() + self.fields.len()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn full_resync_required(&self) -> bool {
        self.full_resync_required
    }

    pub fn record_field(&mut self, owner: OwnerKey, field_id: u32) -> ScriptMutationRecordOutcome {
        if self.full_resync_required {
            return ScriptMutationRecordOutcome::FullResyncRequired;
        }
        if self.owner_resyncs.contains(&owner) {
            return ScriptMutationRecordOutcome::Coalesced;
        }
        let mutation = ScriptFieldMutation { owner, field_id };
        if self.fields.contains(&mutation) {
            return ScriptMutationRecordOutcome::Coalesced;
        }
        if self.pending_len() >= self.capacity {
            self.force_full_resync();
            return ScriptMutationRecordOutcome::FullResyncRequired;
        }
        self.fields.insert(mutation);
        ScriptMutationRecordOutcome::Recorded
    }

    pub fn record_owner_resync(&mut self, owner: OwnerKey) -> ScriptMutationRecordOutcome {
        if self.full_resync_required {
            return ScriptMutationRecordOutcome::FullResyncRequired;
        }
        if self.owner_resyncs.contains(&owner) {
            return ScriptMutationRecordOutcome::Coalesced;
        }
        self.fields.retain(|field| field.owner != owner);
        if self.pending_len() >= self.capacity {
            self.force_full_resync();
            return ScriptMutationRecordOutcome::FullResyncRequired;
        }
        self.owner_resyncs.insert(owner);
        ScriptMutationRecordOutcome::Recorded
    }

    pub fn force_full_resync(&mut self) {
        self.full_resync_required = true;
        self.owner_resyncs.clear();
        self.fields.clear();
    }

    pub fn read(&self) -> ScriptMutationBatch {
        self.batch()
    }

    pub fn drain(&mut self) -> ScriptMutationBatch {
        let batch = self.batch();
        self.clear();
        batch
    }

    pub fn clear(&mut self) {
        self.full_resync_required = false;
        self.owner_resyncs.clear();
        self.fields.clear();
    }

    fn pending_len(&self) -> usize {
        self.owner_resyncs.len() + self.fields.len()
    }

    fn batch(&self) -> ScriptMutationBatch {
        if self.full_resync_required {
            return ScriptMutationBatch {
                full_resync_required: true,
                owner_resyncs: Vec::new(),
                fields: Vec::new(),
            };
        }
        let mut owner_resyncs = self.owner_resyncs.iter().copied().collect::<Vec<_>>();
        owner_resyncs.sort_by_key(owner_sort_key);
        let mut fields = self.fields.iter().copied().collect::<Vec<_>>();
        fields.sort_by_key(|field| (owner_sort_key(&field.owner), field.field_id));
        ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs,
            fields,
        }
    }
}

fn owner_sort_key(owner: &OwnerKey) -> (u32, u64, u64, u64, u64, u64) {
    (
        match owner.owner_kind {
            OwnerKind::Script => 0,
            OwnerKind::Reference => 1,
        },
        owner.entity_bits,
        owner.concrete_type_id,
        owner.layout_id,
        owner.table_owner_id,
        owner.reference_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(entity_bits: u64, type_id: u64) -> OwnerKey {
        OwnerKey::script(entity_bits, type_id, type_id + 100, type_id + 200).unwrap()
    }

    #[test]
    fn repeated_fields_coalesce_and_drain_resets_the_journal() {
        let owner = script(1, 10);
        let mut journal = ScriptMutationJournal::with_capacity(4);

        assert_eq!(
            journal.record_field(owner, 2),
            ScriptMutationRecordOutcome::Recorded
        );
        assert_eq!(
            journal.record_field(owner, 2),
            ScriptMutationRecordOutcome::Coalesced
        );
        assert_eq!(journal.read().fields.len(), 1);

        let drained = journal.drain();
        assert_eq!(
            drained.fields,
            vec![ScriptFieldMutation { owner, field_id: 2 }]
        );
        assert!(journal.is_empty());
    }

    #[test]
    fn script_type_keeps_same_entity_field_mutations_isolated() {
        let first = script(7, 10);
        let second = script(7, 11);
        let mut journal = ScriptMutationJournal::with_capacity(4);

        journal.record_field(first, 3);
        journal.record_field(second, 3);

        let batch = journal.read();
        assert_eq!(batch.fields.len(), 2);
        assert!(batch.fields.contains(&ScriptFieldMutation {
            owner: first,
            field_id: 3,
        }));
        assert!(batch.fields.contains(&ScriptFieldMutation {
            owner: second,
            field_id: 3,
        }));
    }

    #[test]
    fn owner_resync_supersedes_fields_without_cross_owner_loss() {
        let first = script(1, 10);
        let second = script(1, 11);
        let mut journal = ScriptMutationJournal::with_capacity(4);
        journal.record_field(first, 2);
        journal.record_field(first, 3);
        journal.record_field(second, 2);

        assert_eq!(
            journal.record_owner_resync(first),
            ScriptMutationRecordOutcome::Recorded
        );
        assert_eq!(
            journal.record_field(first, 4),
            ScriptMutationRecordOutcome::Coalesced
        );

        let batch = journal.read();
        assert_eq!(batch.owner_resyncs, vec![first]);
        assert_eq!(
            batch.fields,
            vec![ScriptFieldMutation {
                owner: second,
                field_id: 2,
            }]
        );
    }

    #[test]
    fn bounded_overflow_forces_an_explicit_full_resync() {
        let mut journal = ScriptMutationJournal::with_capacity(2);
        journal.record_field(script(1, 10), 1);
        journal.record_field(script(1, 10), 2);

        assert_eq!(
            journal.record_field(script(2, 10), 1),
            ScriptMutationRecordOutcome::FullResyncRequired
        );
        let batch = journal.read();
        assert!(batch.full_resync_required);
        assert!(batch.owner_resyncs.is_empty());
        assert!(batch.fields.is_empty());
    }
}
