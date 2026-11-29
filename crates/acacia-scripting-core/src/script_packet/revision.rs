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
        .try_update(AtomicOrdering::SeqCst, AtomicOrdering::SeqCst, |current| {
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

#[cfg(test)]
#[path = "../tests/script_packet/revision/mod.rs"]
mod tests;
