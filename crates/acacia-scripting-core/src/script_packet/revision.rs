use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;

#[cfg(not(target_has_atomic = "64"))]
use std::cell::Cell;
#[cfg(target_has_atomic = "64")]
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use crate::field_map::{DynamicFieldEntry, FieldBlobEntry, FieldEntry};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct Revision(u64);

impl Revision {
    pub const FIRST: Self = Self(1);

    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 {
            None
        } else {
            Some(Self(value))
        }
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub fn checked_next(self) -> Result<Self, RevisionExhausted> {
        self.0
            .checked_add(1)
            .and_then(Self::new)
            .ok_or(RevisionExhausted)
    }
}

impl From<Revision> for u64 {
    fn from(value: Revision) -> Self {
        value.get()
    }
}

impl TryFrom<u64> for Revision {
    type Error = ZeroRevision;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(ZeroRevision)
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

pub type OwnerRevision = Revision;
pub type FixedRevision = Revision;
pub type DynamicFieldRevision = Revision;
pub type GraphRevision = Revision;
pub type TransactionId = Revision;

#[cfg(target_has_atomic = "64")]
static GLOBAL_STORAGE_EPOCH: AtomicU64 = AtomicU64::new(0);
#[cfg(target_has_atomic = "64")]
static GLOBAL_STORAGE_CLAIMANT: AtomicU64 = AtomicU64::new(0);
#[cfg(target_has_atomic = "64")]
static LAST_STORAGE_CLAIMANT: AtomicU64 = AtomicU64::new(0);

#[cfg(not(target_has_atomic = "64"))]
thread_local! {
    static GLOBAL_STORAGE_EPOCH: Cell<u64> = const { Cell::new(0) };
    static GLOBAL_STORAGE_CLAIMANT: Cell<u64> = const { Cell::new(0) };
    static LAST_STORAGE_CLAIMANT: Cell<u64> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScriptStorageEpoch {
    current: Revision,
    claimant: u64,
}

impl ScriptStorageEpoch {
    pub const fn new(current: Revision) -> Self {
        Self {
            current,
            claimant: 0,
        }
    }

    pub const fn revision(self) -> Revision {
        self.current
    }

    pub const fn get(self) -> u64 {
        self.current.get()
    }

    pub fn advance(&mut self) -> Result<Revision, RevisionExhausted> {
        self.ensure_claimant()?;
        self.current = claim_global_storage_epoch()?;
        set_last_storage_claimant(self.claimant);
        Ok(self.current)
    }

    pub fn claim_for_dispatch(&mut self) -> Result<Revision, RevisionExhausted> {
        self.ensure_claimant()?;
        if global_storage_epoch() == self.current.get() && last_storage_claimant() == self.claimant
        {
            return Ok(self.current);
        }
        self.current = claim_global_storage_epoch()?;
        set_last_storage_claimant(self.claimant);
        Ok(self.current)
    }

    pub fn advance_if(&mut self, changed: bool) -> Result<Revision, RevisionExhausted> {
        if changed {
            self.advance()
        } else {
            Ok(self.current)
        }
    }

    fn ensure_claimant(&mut self) -> Result<(), RevisionExhausted> {
        if self.claimant == 0 {
            self.claimant = claim_global_storage_claimant()?;
        }
        Ok(())
    }
}

impl Default for ScriptStorageEpoch {
    fn default() -> Self {
        let claimant =
            claim_global_storage_claimant().expect("script storage epoch claimant space exhausted");
        let current =
            claim_global_storage_epoch().expect("process-global script storage epoch exhausted");
        set_last_storage_claimant(claimant);
        Self { current, claimant }
    }
}

impl acacia_core::Resource for ScriptStorageEpoch {}

#[cfg(target_has_atomic = "64")]
fn claim_global_storage_epoch() -> Result<Revision, RevisionExhausted> {
    claim_atomic(&GLOBAL_STORAGE_EPOCH)
}

#[cfg(not(target_has_atomic = "64"))]
fn claim_global_storage_epoch() -> Result<Revision, RevisionExhausted> {
    claim_local(&GLOBAL_STORAGE_EPOCH)
}

#[cfg(target_has_atomic = "64")]
fn global_storage_epoch() -> u64 {
    GLOBAL_STORAGE_EPOCH.load(AtomicOrdering::SeqCst)
}

#[cfg(not(target_has_atomic = "64"))]
fn global_storage_epoch() -> u64 {
    GLOBAL_STORAGE_EPOCH.with(Cell::get)
}

#[cfg(target_has_atomic = "64")]
fn claim_global_storage_claimant() -> Result<u64, RevisionExhausted> {
    claim_atomic(&GLOBAL_STORAGE_CLAIMANT).map(Revision::get)
}

#[cfg(not(target_has_atomic = "64"))]
fn claim_global_storage_claimant() -> Result<u64, RevisionExhausted> {
    claim_local(&GLOBAL_STORAGE_CLAIMANT).map(Revision::get)
}

#[cfg(target_has_atomic = "64")]
fn last_storage_claimant() -> u64 {
    LAST_STORAGE_CLAIMANT.load(AtomicOrdering::SeqCst)
}

#[cfg(not(target_has_atomic = "64"))]
fn last_storage_claimant() -> u64 {
    LAST_STORAGE_CLAIMANT.with(Cell::get)
}

#[cfg(target_has_atomic = "64")]
fn set_last_storage_claimant(claimant: u64) {
    LAST_STORAGE_CLAIMANT.store(claimant, AtomicOrdering::SeqCst);
}

#[cfg(not(target_has_atomic = "64"))]
fn set_last_storage_claimant(claimant: u64) {
    LAST_STORAGE_CLAIMANT.with(|last| last.set(claimant));
}

#[cfg(target_has_atomic = "64")]
fn claim_atomic(counter: &AtomicU64) -> Result<Revision, RevisionExhausted> {
    let previous = counter
        .fetch_update(AtomicOrdering::SeqCst, AtomicOrdering::SeqCst, |current| {
            current.checked_add(1).filter(|next| *next != 0)
        })
        .map_err(|_| RevisionExhausted)?;
    Revision::new(previous + 1).ok_or(RevisionExhausted)
}

#[cfg(not(target_has_atomic = "64"))]
fn claim_local(
    counter: &'static std::thread::LocalKey<Cell<u64>>,
) -> Result<Revision, RevisionExhausted> {
    counter.with(|counter| {
        let next = counter
            .get()
            .checked_add(1)
            .and_then(Revision::new)
            .ok_or(RevisionExhausted)?;
        counter.set(next.get());
        Ok(next)
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZeroRevision;

impl fmt::Display for ZeroRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("revisions and identifiers must be nonzero")
    }
}

impl std::error::Error for ZeroRevision {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RevisionExhausted;

impl fmt::Display for RevisionExhausted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the monotonic revision or identifier space is exhausted")
    }
}

impl std::error::Error for RevisionExhausted {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RevisionReservation {
    first: Revision,
    last: Revision,
}

impl RevisionReservation {
    pub const fn first(self) -> Revision {
        self.first
    }

    pub const fn last(self) -> Revision {
        self.last
    }

    pub const fn len(self) -> u64 {
        self.last.get() - self.first.get() + 1
    }

    pub const fn is_empty(self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RevisionCounter {
    current: u64,
}

impl RevisionCounter {
    pub const fn new() -> Self {
        Self { current: 0 }
    }

    pub const fn with_current(current: Revision) -> Self {
        Self {
            current: current.get(),
        }
    }

    pub const fn current(self) -> Option<Revision> {
        Revision::new(self.current)
    }

    pub fn next_revision(&mut self) -> Result<Revision, RevisionExhausted> {
        Ok(self.reserve(1)?.first())
    }

    pub fn reserve(&mut self, count: u64) -> Result<RevisionReservation, RevisionExhausted> {
        if count == 0 {
            return Err(RevisionExhausted);
        }

        let first = self.current.checked_add(1).ok_or(RevisionExhausted)?;
        let last = self.current.checked_add(count).ok_or(RevisionExhausted)?;
        let first = Revision::new(first).ok_or(RevisionExhausted)?;
        let last = Revision::new(last).ok_or(RevisionExhausted)?;
        self.current = last.get();

        Ok(RevisionReservation { first, last })
    }

    pub fn burn(&mut self, count: u64) -> Result<RevisionReservation, RevisionExhausted> {
        self.reserve(count)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FieldStorage {
    Fixed,
    Dynamic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldIdAssignment {
    pub id: u32,
    pub storage: FieldStorage,
    pub canonical_name: String,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicFieldIds {
    assignments: Vec<FieldIdAssignment>,
    names: HashMap<String, u32>,
}

impl DeterministicFieldIds {
    pub fn from_blob(entry: &FieldBlobEntry) -> Result<Self, FieldIdError> {
        Self::new(&entry.fields, &entry.dynamic_fields)
    }

    pub fn new(
        fixed_fields: &[FieldEntry],
        dynamic_fields: &[DynamicFieldEntry],
    ) -> Result<Self, FieldIdError> {
        let total = fixed_fields
            .len()
            .checked_add(dynamic_fields.len())
            .ok_or(FieldIdError::TooManyFields)?;
        if total > u32::MAX as usize {
            return Err(FieldIdError::TooManyFields);
        }

        let mut fixed = fixed_fields.iter().collect::<Vec<_>>();
        fixed.sort_by(|left, right| {
            left.ecs_offset
                .cmp(&right.ecs_offset)
                .then_with(|| compare_utf16_ordinal(&left.name, &right.name))
                .then_with(|| left.type_tag.cmp(&right.type_tag))
        });
        for pair in fixed.windows(2) {
            if pair[0].ecs_offset == pair[1].ecs_offset
                && pair[0].name == pair[1].name
                && pair[0].type_tag == pair[1].type_tag
            {
                return Err(FieldIdError::DuplicateFixedLeaf {
                    ecs_offset: pair[0].ecs_offset,
                    name: pair[0].name.clone(),
                    type_tag: pair[0].type_tag,
                });
            }
        }

        let mut dynamic = dynamic_fields.iter().collect::<Vec<_>>();
        dynamic.sort_by(|left, right| compare_utf16_ordinal(&left.name, &right.name));

        let mut pending = Vec::with_capacity(total);
        pending.extend(fixed.into_iter().map(|field| {
            (
                FieldStorage::Fixed,
                field.name.as_str(),
                field.aliases.as_slice(),
            )
        }));
        pending.extend(dynamic.into_iter().map(|field| {
            (
                FieldStorage::Dynamic,
                field.name.as_str(),
                field.aliases.as_slice(),
            )
        }));

        let mut canonical_names = HashMap::with_capacity(total);
        for (index, (_, name, _)) in pending.iter().enumerate() {
            validate_field_name(name, None)?;
            let id = u32::try_from(index + 1).map_err(|_| FieldIdError::TooManyFields)?;
            if let Some(previous_id) = canonical_names.insert((*name).to_owned(), id) {
                return Err(FieldIdError::DuplicateCanonicalName {
                    name: (*name).to_owned(),
                    first_id: previous_id,
                    second_id: id,
                });
            }
        }

        let mut names = canonical_names.clone();
        let mut assignments = Vec::with_capacity(total);
        for (index, (storage, canonical_name, aliases)) in pending.into_iter().enumerate() {
            let id = u32::try_from(index + 1).map_err(|_| FieldIdError::TooManyFields)?;
            let mut local_aliases = HashMap::<&str, ()>::with_capacity(aliases.len());
            for alias in aliases {
                validate_field_name(alias, Some(canonical_name))?;
                if alias == canonical_name {
                    return Err(FieldIdError::AliasRepeatsCanonical {
                        canonical_name: canonical_name.to_owned(),
                    });
                }
                if local_aliases.insert(alias.as_str(), ()).is_some() {
                    return Err(FieldIdError::DuplicateAlias {
                        canonical_name: canonical_name.to_owned(),
                        alias: alias.clone(),
                    });
                }
                if let Some(previous_id) = names.insert(alias.clone(), id) {
                    let previous_name = assignments
                        .get(previous_id as usize - 1)
                        .map(|assignment: &FieldIdAssignment| assignment.canonical_name.clone())
                        .unwrap_or_else(|| alias.clone());
                    return Err(FieldIdError::AliasCollision {
                        alias: alias.clone(),
                        first_id: previous_id,
                        first_canonical_name: previous_name,
                        second_id: id,
                        second_canonical_name: canonical_name.to_owned(),
                    });
                }
            }
            assignments.push(FieldIdAssignment {
                id,
                storage,
                canonical_name: canonical_name.to_owned(),
                aliases: aliases.to_vec(),
            });
        }

        Ok(Self { assignments, names })
    }

    pub fn id_for_name(&self, name: &str) -> Option<u32> {
        self.names.get(name).copied()
    }

    pub fn assignments(&self) -> &[FieldIdAssignment] {
        &self.assignments
    }

    pub fn len(&self) -> usize {
        self.assignments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.assignments.is_empty()
    }
}

fn compare_utf16_ordinal(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn validate_field_name(name: &str, canonical_name: Option<&str>) -> Result<(), FieldIdError> {
    if name.is_empty() {
        return Err(FieldIdError::EmptyName {
            canonical_name: canonical_name.map(str::to_owned),
        });
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FieldIdError {
    TooManyFields,
    EmptyName {
        canonical_name: Option<String>,
    },
    DuplicateFixedLeaf {
        ecs_offset: u16,
        name: String,
        type_tag: u8,
    },
    DuplicateCanonicalName {
        name: String,
        first_id: u32,
        second_id: u32,
    },
    AliasRepeatsCanonical {
        canonical_name: String,
    },
    DuplicateAlias {
        canonical_name: String,
        alias: String,
    },
    AliasCollision {
        alias: String,
        first_id: u32,
        first_canonical_name: String,
        second_id: u32,
        second_canonical_name: String,
    },
}

impl fmt::Display for FieldIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyFields => formatter.write_str("field ID space is exhausted"),
            Self::EmptyName { canonical_name } => match canonical_name {
                Some(canonical_name) => {
                    write!(formatter, "field {canonical_name} has an empty alias")
                }
                None => formatter.write_str("field has an empty canonical name"),
            },
            Self::DuplicateFixedLeaf {
                ecs_offset,
                name,
                type_tag,
            } => write!(
                formatter,
                "duplicate fixed field leaf {name} at offset {ecs_offset} with tag {type_tag}"
            ),
            Self::DuplicateCanonicalName {
                name,
                first_id,
                second_id,
            } => write!(
                formatter,
                "canonical field name {name} is assigned to both IDs {first_id} and {second_id}"
            ),
            Self::AliasRepeatsCanonical { canonical_name } => write!(
                formatter,
                "field {canonical_name} repeats its canonical name as an alias"
            ),
            Self::DuplicateAlias {
                canonical_name,
                alias,
            } => write!(
                formatter,
                "field {canonical_name} repeats alias {alias}"
            ),
            Self::AliasCollision {
                alias,
                first_id,
                first_canonical_name,
                second_id,
                second_canonical_name,
            } => write!(
                formatter,
                "alias {alias} maps to both {first_canonical_name} (ID {first_id}) and {second_canonical_name} (ID {second_id})"
            ),
        }
    }
}

impl std::error::Error for FieldIdError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_map::DynamicFieldKind;

    fn fixed(name: &str, ecs_offset: u16, type_tag: u8, aliases: &[&str]) -> FieldEntry {
        FieldEntry {
            replication: Default::default(),
            type_tag,
            ecs_offset,
            name: name.to_owned(),
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
        }
    }

    fn dynamic(name: &str, aliases: &[&str]) -> DynamicFieldEntry {
        DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: 13,
            name: name.to_owned(),
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }
    }

    #[test]
    fn counter_starts_at_one_and_never_reuses_burned_values() {
        let mut counter = RevisionCounter::new();
        assert_eq!(counter.next_revision().unwrap(), Revision::FIRST);

        let burned = counter.burn(3).unwrap();
        assert_eq!(burned.first().get(), 2);
        assert_eq!(burned.last().get(), 4);
        assert_eq!(burned.len(), 3);
        assert_eq!(counter.next_revision().unwrap().get(), 5);
    }

    #[test]
    fn failed_reservation_does_not_wrap_or_change_the_counter() {
        let current = Revision::new(u64::MAX - 1).unwrap();
        let mut counter = RevisionCounter::with_current(current);

        assert_eq!(counter.reserve(2), Err(RevisionExhausted));
        assert_eq!(counter.current(), Some(current));
        assert_eq!(counter.next_revision().unwrap().get(), u64::MAX);
        assert_eq!(counter.next_revision(), Err(RevisionExhausted));
    }

    #[test]
    fn zero_is_not_a_wire_revision() {
        assert_eq!(Revision::try_from(0), Err(ZeroRevision));
        assert_eq!(Revision::try_from(1).unwrap(), Revision::FIRST);
    }

    #[test]
    fn storage_epochs_are_monotonic_across_sequential_and_interleaved_worlds() {
        let mut first = ScriptStorageEpoch::default();
        let mut second = ScriptStorageEpoch::default();
        assert!(second.get() > first.get());

        let second_dispatch = second.claim_for_dispatch().unwrap();
        let first_dispatch = first.claim_for_dispatch().unwrap();
        assert!(first_dispatch > second_dispatch);
        let second_again = second.claim_for_dispatch().unwrap();
        assert!(second_again > first_dispatch);
        assert_eq!(second.claim_for_dispatch().unwrap(), second_again);
    }

    #[test]
    fn concurrent_world_epoch_claims_are_process_unique() {
        let mut epochs = (0..8)
            .map(|_| std::thread::spawn(|| ScriptStorageEpoch::default().get()))
            .map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>();
        epochs.sort_unstable();
        epochs.dedup();
        assert_eq!(epochs.len(), 8);
    }

    #[test]
    fn world_snapshots_do_not_clone_storage_epoch_claimants() {
        let mut source = acacia_ecs::World::new();
        source.insert_resource(ScriptStorageEpoch::default());
        let source_epoch = source.resource::<ScriptStorageEpoch>().get();
        let mut snapshot = source.snapshot();
        assert!(snapshot.get_resource::<ScriptStorageEpoch>().is_none());
        snapshot.insert_resource(ScriptStorageEpoch::default());
        assert!(snapshot.resource::<ScriptStorageEpoch>().get() > source_epoch);
    }

    #[test]
    fn field_ids_follow_fixed_layout_then_utf16_ordinal_dynamic_names() {
        let supplementary = "\u{10000}";
        let private_use = "\u{e000}";
        let fixed_fields = vec![
            fixed("laterOffset", 8, 1, &["oldLater"]),
            fixed(private_use, 4, 2, &[]),
            fixed(supplementary, 4, 2, &["oldSupplementary"]),
        ];
        let dynamic_fields = vec![dynamic("zeta", &[]), dynamic("alpha", &["oldAlpha"])];

        let ids = DeterministicFieldIds::new(&fixed_fields, &dynamic_fields).unwrap();
        let names = ids
            .assignments()
            .iter()
            .map(|assignment| assignment.canonical_name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![supplementary, private_use, "laterOffset", "alpha", "zeta"]
        );
        assert_eq!(ids.id_for_name("oldSupplementary"), Some(1));
        assert_eq!(ids.id_for_name("oldLater"), Some(3));
        assert_eq!(ids.id_for_name("oldAlpha"), Some(4));
        assert_eq!(ids.id_for_name("missing"), None);
    }

    #[test]
    fn field_id_assignment_rejects_duplicate_names_and_alias_inconsistency() {
        let duplicate =
            DeterministicFieldIds::new(&[fixed("same", 0, 1, &[])], &[dynamic("same", &[])]);
        assert!(matches!(
            duplicate,
            Err(FieldIdError::DuplicateCanonicalName { .. })
        ));

        let canonical_collision = DeterministicFieldIds::new(
            &[fixed("first", 0, 1, &["second"])],
            &[dynamic("second", &[])],
        );
        assert!(matches!(
            canonical_collision,
            Err(FieldIdError::AliasCollision { .. })
        ));

        let repeated_alias =
            DeterministicFieldIds::new(&[fixed("first", 0, 1, &["old", "old"])], &[]);
        assert!(matches!(
            repeated_alias,
            Err(FieldIdError::DuplicateAlias { .. })
        ));
    }
}
