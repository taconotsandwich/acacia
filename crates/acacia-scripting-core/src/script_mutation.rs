use std::cell::RefCell;
use std::collections::HashSet;
use std::marker::PhantomData;
use std::rc::Rc;

use acacia_core::Resource;
use acacia_ecs::World;

use crate::script_packet::revision::{Revision, RevisionExhausted, ScriptStorageEpoch};
use crate::script_packet::wire::{OwnerKey, OwnerKind};

pub const DEFAULT_SCRIPT_MUTATION_CAPACITY: usize = 4_096;

thread_local! {
    static ACTIVE_STORAGE_MUTATION_PUBLICATIONS: RefCell<Vec<ActiveStorageMutationPublication>> =
        const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
struct ActiveStorageMutationPublication {
    world: usize,
    revision: Revision,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ScriptFieldMutation {
    pub owner: OwnerKey,
    pub field_id: u32,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ScriptStorageMutation {
    owner: OwnerKey,
    removed: bool,
}

impl ScriptStorageMutation {
    pub const fn updated(owner: OwnerKey) -> Self {
        Self {
            owner,
            removed: false,
        }
    }

    pub const fn removed(owner: OwnerKey) -> Self {
        Self {
            owner,
            removed: true,
        }
    }

    pub const fn owner(self) -> OwnerKey {
        self.owner
    }

    pub const fn is_removed(self) -> bool {
        self.removed
    }
}

pub type ScriptStorageMutationObserverFn = fn(&mut World, &[ScriptStorageMutation]);

#[derive(Clone, Copy)]
pub struct ScriptStorageMutationObserver {
    callback: ScriptStorageMutationObserverFn,
}

impl ScriptStorageMutationObserver {
    pub const fn new(callback: ScriptStorageMutationObserverFn) -> Self {
        Self { callback }
    }

    fn observe(self, world: &mut World, mutations: &[ScriptStorageMutation]) {
        (self.callback)(world, mutations);
    }
}

impl Resource for ScriptStorageMutationObserver {}

#[must_use]
pub struct ScriptStorageMutationPublication {
    world: usize,
    revision: Revision,
    active: bool,
    not_send: PhantomData<Rc<()>>,
}

impl ScriptStorageMutationPublication {
    pub fn revision(&self) -> Revision {
        active_storage_mutation_revision_for_world(self.world).unwrap_or(self.revision)
    }

    pub fn invalidate(&self, world: &mut World, mutations: &[ScriptStorageMutation]) {
        self.assert_world(world);
        if mutations.is_empty() {
            return;
        }
        let observer = world
            .get_resource::<ScriptStorageMutationObserver>()
            .copied();
        if let Some(observer) = observer {
            observer.observe(world, mutations);
        }
    }

    pub fn finish(mut self, world: &mut World, mutations: &[ScriptStorageMutation]) -> Revision {
        self.assert_world(world);
        let revision = self.revision();
        if world.get_resource::<ScriptMutationJournal>().is_none() {
            world.insert_resource(ScriptMutationJournal::default());
        }
        let journal = world.resource_mut::<ScriptMutationJournal>();
        for mutation in mutations {
            journal.record_owner_resync(mutation.owner());
        }
        self.deactivate();
        revision
    }

    fn assert_world(&self, world: &World) {
        assert_eq!(
            self.world,
            world_identity(world),
            "script storage mutation publication used with a different World"
        );
    }

    fn deactivate(&mut self) {
        if !self.active {
            return;
        }
        ACTIVE_STORAGE_MUTATION_PUBLICATIONS.with(|publications| {
            let mut publications = publications.borrow_mut();
            if let Some(index) = publications
                .iter()
                .rposition(|publication| publication.world == self.world)
            {
                publications.remove(index);
            }
        });
        self.active = false;
    }
}

impl Drop for ScriptStorageMutationPublication {
    fn drop(&mut self) {
        self.deactivate();
    }
}

pub fn begin_script_storage_mutation_publication(
    world: &mut World,
    has_mutations: bool,
) -> Result<Option<ScriptStorageMutationPublication>, RevisionExhausted> {
    if !has_mutations {
        return Ok(None);
    }
    let world_identity = world_identity(world);
    assert!(
        active_script_storage_mutation_publication_revision(world).is_none(),
        "nested script storage mutation publication for the same World"
    );
    let revision = advance_storage_epoch(world)?;
    ACTIVE_STORAGE_MUTATION_PUBLICATIONS.with(|publications| {
        publications
            .borrow_mut()
            .push(ActiveStorageMutationPublication {
                world: world_identity,
                revision,
            });
    });
    let publication = ScriptStorageMutationPublication {
        world: world_identity,
        revision,
        active: true,
        not_send: PhantomData,
    };
    if world.get_resource::<ScriptMutationJournal>().is_none() {
        world.insert_resource(ScriptMutationJournal::default());
    }
    Ok(Some(publication))
}

pub fn advance_or_join_script_storage_mutation_publication(
    world: &mut World,
) -> Result<Revision, RevisionExhausted> {
    if let Some(revision) = active_script_storage_mutation_publication_revision(world) {
        return Ok(revision);
    }
    advance_storage_epoch(world)
}

pub fn advance_script_storage_mutation_publication(
    world: &mut World,
) -> Result<Revision, RevisionExhausted> {
    let world_identity = world_identity(world);
    if active_storage_mutation_revision_for_world(world_identity).is_none() {
        return advance_storage_epoch(world);
    }
    let revision = if let Some(epoch) = world.get_resource_mut::<ScriptStorageEpoch>() {
        epoch.advance()?
    } else {
        panic!("active script storage publication lost ScriptStorageEpoch");
    };
    update_active_storage_mutation_revision(world_identity, revision);
    Ok(revision)
}

pub(crate) fn claim_script_storage_epoch_for_dispatch(
    world: &mut World,
) -> Result<Revision, RevisionExhausted> {
    let world_identity = world_identity(world);
    let publication_active = active_storage_mutation_revision_for_world(world_identity).is_some();
    let revision = world
        .get_resource_mut::<ScriptStorageEpoch>()
        .expect("managed dispatch requires ScriptStorageEpoch")
        .claim_for_dispatch()?;
    if publication_active {
        update_active_storage_mutation_revision(world_identity, revision);
    }
    Ok(revision)
}

fn update_active_storage_mutation_revision(world: usize, revision: Revision) {
    ACTIVE_STORAGE_MUTATION_PUBLICATIONS.with(|publications| {
        let mut publications = publications.borrow_mut();
        let publication = publications
            .iter_mut()
            .rfind(|publication| publication.world == world)
            .expect("active script storage publication disappeared during mutation");
        publication.revision = revision;
    });
}

pub fn publish_script_storage_mutations(
    world: &mut World,
    mutations: &[ScriptStorageMutation],
) -> Result<Option<Revision>, RevisionExhausted> {
    let Some(publication) =
        begin_script_storage_mutation_publication(world, !mutations.is_empty())?
    else {
        return Ok(None);
    };
    publication.invalidate(world, mutations);
    Ok(Some(publication.finish(world, mutations)))
}

pub(crate) fn active_script_storage_mutation_publication_revision(
    world: &World,
) -> Option<Revision> {
    active_storage_mutation_revision_for_world(world_identity(world))
}

fn active_storage_mutation_revision_for_world(world: usize) -> Option<Revision> {
    ACTIVE_STORAGE_MUTATION_PUBLICATIONS.with(|publications| {
        publications
            .borrow()
            .iter()
            .rfind(|publication| publication.world == world)
            .map(|publication| publication.revision)
    })
}

fn advance_storage_epoch(world: &mut World) -> Result<Revision, RevisionExhausted> {
    if let Some(epoch) = world.get_resource_mut::<ScriptStorageEpoch>() {
        return epoch.advance();
    }
    let mut epoch = ScriptStorageEpoch::new(Revision::FIRST);
    let revision = epoch.advance()?;
    world.insert_resource(epoch);
    Ok(revision)
}

fn world_identity(world: &World) -> usize {
    std::ptr::from_ref(world).addr()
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

    #[derive(Default)]
    struct StorageMutationObservation {
        calls: usize,
        epoch: Option<Revision>,
        journal_was_empty: bool,
        mutations: Vec<ScriptStorageMutation>,
    }

    impl Resource for StorageMutationObservation {}

    fn observe_storage_mutations(world: &mut World, mutations: &[ScriptStorageMutation]) {
        let epoch = world.resource::<ScriptStorageEpoch>().revision();
        let journal_was_empty = world.resource::<ScriptMutationJournal>().is_empty();
        let observation = world.resource_mut::<StorageMutationObservation>();
        observation.calls += 1;
        observation.epoch = Some(epoch);
        observation.journal_was_empty = journal_was_empty;
        observation.mutations.extend_from_slice(mutations);
    }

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

    #[test]
    fn empty_storage_publication_is_a_resource_and_observer_no_op() {
        let mut world = World::new();
        world.insert_resource(StorageMutationObservation::default());
        world.insert_resource(ScriptStorageMutationObserver::new(
            observe_storage_mutations,
        ));

        assert_eq!(publish_script_storage_mutations(&mut world, &[]), Ok(None));
        assert!(world.get_resource::<ScriptStorageEpoch>().is_none());
        assert!(world.get_resource::<ScriptMutationJournal>().is_none());
        assert_eq!(world.resource::<StorageMutationObservation>().calls, 0);
    }

    #[test]
    fn two_phase_storage_publication_orders_epoch_observer_and_journal() {
        let mut world = World::new();
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(StorageMutationObservation::default());
        world.insert_resource(ScriptStorageMutationObserver::new(
            observe_storage_mutations,
        ));
        let previous_epoch = world.resource::<ScriptStorageEpoch>().revision();
        let mutations = [
            ScriptStorageMutation::updated(script(7, 10)),
            ScriptStorageMutation::removed(script(8, 11)),
        ];

        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let publication_revision = publication.revision();
        assert_ne!(publication_revision, previous_epoch);
        assert_eq!(
            world.resource::<ScriptStorageEpoch>().revision(),
            publication_revision
        );
        assert!(world.resource::<ScriptMutationJournal>().is_empty());

        publication.invalidate(&mut world, &mutations);
        let observation = world.resource::<StorageMutationObservation>();
        assert_eq!(observation.calls, 1);
        assert_eq!(observation.epoch, Some(publication_revision));
        assert!(observation.journal_was_empty);
        assert_eq!(observation.mutations, mutations);

        assert_eq!(
            publication.finish(&mut world, &mutations),
            publication_revision
        );
        assert_eq!(
            world.resource::<ScriptStorageEpoch>().revision(),
            publication_revision
        );
        let batch = world.resource::<ScriptMutationJournal>().read();
        assert_eq!(batch.owner_resyncs, vec![script(7, 10), script(8, 11)]);
    }

    #[test]
    fn one_shot_storage_publication_composes_the_two_phase_contract() {
        let mut world = World::new();
        world.insert_resource(StorageMutationObservation::default());
        world.insert_resource(ScriptStorageMutationObserver::new(
            observe_storage_mutations,
        ));
        let mutation = ScriptStorageMutation::removed(script(9, 12));

        let revision = publish_script_storage_mutations(&mut world, &[mutation])
            .unwrap()
            .unwrap();

        assert_eq!(world.resource::<ScriptStorageEpoch>().revision(), revision);
        assert_eq!(world.resource::<StorageMutationObservation>().calls, 1);
        assert_eq!(
            world
                .resource::<ScriptMutationJournal>()
                .read()
                .owner_resyncs,
            vec![mutation.owner()]
        );
    }

    #[test]
    fn nested_native_epoch_publication_joins_the_active_world_revision() {
        let mut world = World::new();
        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let revision = publication.revision();

        assert_eq!(
            advance_or_join_script_storage_mutation_publication(&mut world).unwrap(),
            revision
        );
        assert_eq!(world.resource::<ScriptStorageEpoch>().revision(), revision);

        publication.finish(&mut world, &[]);
        let next = advance_or_join_script_storage_mutation_publication(&mut world).unwrap();
        assert_ne!(next, revision);
    }

    #[test]
    fn nested_packet_mutation_advances_the_active_publication_revision() {
        let mut world = World::new();
        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let initial = publication.revision();

        let advanced = advance_script_storage_mutation_publication(&mut world).unwrap();
        assert_ne!(advanced, initial);
        assert_eq!(publication.revision(), advanced);
        assert_eq!(
            advance_or_join_script_storage_mutation_publication(&mut world).unwrap(),
            advanced
        );
        assert_eq!(publication.finish(&mut world, &[]), advanced);
    }

    #[test]
    fn active_publication_refreshes_after_another_world_claim_before_dispatch() {
        let mut first = World::new();
        let publication = begin_script_storage_mutation_publication(&mut first, true)
            .unwrap()
            .unwrap();
        let first_revision = publication.revision();
        let second_revision = ScriptStorageEpoch::default().revision();
        assert!(second_revision > first_revision);

        let refreshed = claim_script_storage_epoch_for_dispatch(&mut first).unwrap();
        assert!(refreshed > second_revision);
        assert_eq!(publication.revision(), refreshed);
        assert_eq!(publication.finish(&mut first, &[]), refreshed);
    }

    #[test]
    fn dropped_publication_clears_the_active_world_after_unwind() {
        let mut world = World::new();
        let mut abandoned_revision = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let publication = begin_script_storage_mutation_publication(&mut world, true)
                .unwrap()
                .unwrap();
            abandoned_revision = Some(publication.revision());
            panic!("abort storage publication");
        }));
        assert!(result.is_err());

        let next = advance_or_join_script_storage_mutation_publication(&mut world).unwrap();
        assert_ne!(Some(next), abandoned_revision);
    }
}
