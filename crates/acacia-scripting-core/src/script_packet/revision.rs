use std::fmt;

#[cfg(not(target_has_atomic = "64"))]
use std::cell::Cell;
#[cfg(target_has_atomic = "64")]
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct Revision(u64);

impl Revision {
    pub const FIRST: Self = Self(1);

    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    pub fn checked_next(self) -> Result<Self, RevisionExhausted> {
        self.0.checked_add(1).and_then(Self::new).ok_or(RevisionExhausted)
    }
}

impl From<Revision> for u64 {
    fn from(value: Revision) -> Self {
        value.value()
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
struct StorageEpochAuthority {
    epoch: AtomicU64,
    claimant: AtomicU64,
    last_claimant: AtomicU64,
}

#[cfg(target_has_atomic = "64")]
impl StorageEpochAuthority {
    const fn new() -> Self {
        Self {
            epoch: AtomicU64::new(0),
            claimant: AtomicU64::new(0),
            last_claimant: AtomicU64::new(0),
        }
    }

    fn claim_epoch(&self) -> Result<Revision, RevisionExhausted> {
        claim_atomic(&self.epoch)
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(AtomicOrdering::SeqCst)
    }

    fn claim_claimant(&self) -> Result<u64, RevisionExhausted> {
        claim_atomic(&self.claimant).map(Revision::value)
    }

    fn last_claimant(&self) -> u64 {
        self.last_claimant.load(AtomicOrdering::SeqCst)
    }

    fn set_last_claimant(&self, claimant: u64) {
        self.last_claimant.store(claimant, AtomicOrdering::SeqCst);
    }
}

#[cfg(not(target_has_atomic = "64"))]
struct StorageEpochAuthority {
    epoch: Cell<u64>,
    claimant: Cell<u64>,
    last_claimant: Cell<u64>,
}

#[cfg(not(target_has_atomic = "64"))]
impl StorageEpochAuthority {
    const fn new() -> Self {
        Self {
            epoch: Cell::new(0),
            claimant: Cell::new(0),
            last_claimant: Cell::new(0),
        }
    }

    fn claim_epoch(&self) -> Result<Revision, RevisionExhausted> {
        claim_cell(&self.epoch)
    }

    fn epoch(&self) -> u64 {
        self.epoch.get()
    }

    fn claim_claimant(&self) -> Result<u64, RevisionExhausted> {
        claim_cell(&self.claimant).map(Revision::value)
    }

    fn last_claimant(&self) -> u64 {
        self.last_claimant.get()
    }

    fn set_last_claimant(&self, claimant: u64) {
        self.last_claimant.set(claimant);
    }
}

#[cfg(target_has_atomic = "64")]
static GLOBAL_STORAGE_AUTHORITY: StorageEpochAuthority = StorageEpochAuthority::new();

#[cfg(not(target_has_atomic = "64"))]
thread_local! {
    static GLOBAL_STORAGE_AUTHORITY: StorageEpochAuthority = const { StorageEpochAuthority::new() };
}

#[cfg(target_has_atomic = "64")]
fn with_global_authority<T>(f: impl FnOnce(&StorageEpochAuthority) -> T) -> T {
    f(&GLOBAL_STORAGE_AUTHORITY)
}

#[cfg(not(target_has_atomic = "64"))]
fn with_global_authority<T>(f: impl FnOnce(&StorageEpochAuthority) -> T) -> T {
    GLOBAL_STORAGE_AUTHORITY.with(f)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScriptStorageEpoch {
    current: Revision,
    claimant: u64,
}

impl ScriptStorageEpoch {
    pub const fn new(current: Revision) -> Self {
        Self { current, claimant: 0 }
    }

    pub const fn revision(self) -> Revision {
        self.current
    }

    pub const fn get(self) -> u64 {
        self.current.value()
    }

    pub fn advance(&mut self) -> Result<Revision, RevisionExhausted> {
        with_global_authority(|authority| self.advance_in(authority))
    }

    pub fn claim_for_dispatch(&mut self) -> Result<Revision, RevisionExhausted> {
        with_global_authority(|authority| self.claim_for_dispatch_in(authority))
    }

    pub fn advance_if(&mut self, changed: bool) -> Result<Revision, RevisionExhausted> {
        if changed { self.advance() } else { Ok(self.current) }
    }

    fn default_in(authority: &StorageEpochAuthority) -> Self {
        let claimant = authority
            .claim_claimant()
            .expect("script storage epoch claimant space exhausted");
        let current = authority
            .claim_epoch()
            .expect("process-global script storage epoch exhausted");
        authority.set_last_claimant(claimant);
        Self { current, claimant }
    }

    fn advance_in(&mut self, authority: &StorageEpochAuthority) -> Result<Revision, RevisionExhausted> {
        self.ensure_claimant_in(authority)?;
        self.current = authority.claim_epoch()?;
        authority.set_last_claimant(self.claimant);
        Ok(self.current)
    }

    fn claim_for_dispatch_in(&mut self, authority: &StorageEpochAuthority) -> Result<Revision, RevisionExhausted> {
        self.ensure_claimant_in(authority)?;
        if authority.epoch() == self.current.value() && authority.last_claimant() == self.claimant {
            return Ok(self.current);
        }
        self.current = authority.claim_epoch()?;
        authority.set_last_claimant(self.claimant);
        Ok(self.current)
    }

    fn ensure_claimant_in(&mut self, authority: &StorageEpochAuthority) -> Result<(), RevisionExhausted> {
        if self.claimant == 0 {
            self.claimant = authority.claim_claimant()?;
        }
        Ok(())
    }
}

impl Default for ScriptStorageEpoch {
    fn default() -> Self {
        with_global_authority(Self::default_in)
    }
}

impl acacia_core::Resource for ScriptStorageEpoch {}

#[cfg(target_has_atomic = "64")]
fn claim_atomic(counter: &AtomicU64) -> Result<Revision, RevisionExhausted> {
    let previous = counter
        .try_update(AtomicOrdering::SeqCst, AtomicOrdering::SeqCst, |current| {
            current.checked_add(1).filter(|next| *next != 0)
        })
        .map_err(|_| RevisionExhausted)?;
    Revision::new(previous + 1).ok_or(RevisionExhausted)
}

#[cfg(not(target_has_atomic = "64"))]
fn claim_cell(counter: &Cell<u64>) -> Result<Revision, RevisionExhausted> {
    let next = counter
        .get()
        .checked_add(1)
        .and_then(Revision::new)
        .ok_or(RevisionExhausted)?;
    counter.set(next.value());
    Ok(next)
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
        self.last.value() - self.first.value() + 1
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
            current: current.value(),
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
        self.current = last.value();

        Ok(RevisionReservation { first, last })
    }

    pub fn burn(&mut self, count: u64) -> Result<RevisionReservation, RevisionExhausted> {
        self.reserve(count)
    }
}

#[cfg(test)]
#[path = "../tests/script_packet/revision/mod.rs"]
mod tests;
