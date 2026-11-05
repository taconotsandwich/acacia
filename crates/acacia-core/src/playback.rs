//! The execution contract every animation playback shares: its identity, the
//! caller that owns it, its result and how long that result stays queryable.
//!
//! A task waiting on a playback, the playback's own result and what it still
//! contributes to the visible pose are separate: a cancelled playback can still
//! be fading out, and a completed one can still be holding its last pose.

use alloc::vec::Vec;

use portable_atomic::{AtomicU64, Ordering};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

mod inspection;

pub use inspection::{
    PLAYBACK_HISTORY_CAPACITY, PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackHistory,
    PlaybackHistoryEntry, PlaybackHistoryEvent, PlaybackPhase, PlaybackRow,
    SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};

/// How many terminal results one table keeps before evicting the oldest.
pub const PLAYBACK_RESULT_RETENTION: usize = 32;

/// Identity of one playback on one animator. Never reused by that animator
/// while it lives. Zero is never issued.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct PlaybackHandle(u64);

impl PlaybackHandle {
    pub const INVALID: Self = Self(0);

    pub const fn from_raw(id: u64) -> Self {
        Self(id)
    }

    pub const fn id(self) -> u64 {
        self.0
    }

    pub const fn is_valid(self) -> bool {
        self.0 != 0
    }
}

/// Opaque identity of the execution that started a playback. The caller chooses
/// it; animation only compares it. Zero means no owner.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct PlaybackOwner(u64);

impl PlaybackOwner {
    pub const NONE: Self = Self(0);

    pub const fn from_raw(id: u64) -> Self {
        Self(id)
    }

    pub const fn id(self) -> u64 {
        self.0
    }
}

/// What became of a playback. The first terminal value recorded is final.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackResult {
    /// Never issued, released, or evicted from the retained results.
    Unknown = 0,
    /// Issued and not yet ended, including while its request is still queued.
    Active = 1,
    /// Played to its end.
    Completed = 2,
    /// Another request took its place.
    Interrupted = 3,
    /// Stopped by a caller or by its owner exiting.
    Cancelled = 4,
    /// Its animator, entity, asset or target state went away.
    TargetLost = 5,
    /// Refused when applied; it never played.
    Rejected = 6,
}

impl PlaybackResult {
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Self::Unknown | Self::Active)
    }
}

/// What a playback still contributes to the pose, whatever its result says.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackContribution {
    None = 0,
    /// Holds authority over its target.
    Active = 1,
    /// Fading out, with no authority left over anything newer.
    Outgoing = 2,
}

/// How a stop ends the visible pose.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackStop {
    #[default]
    BlendOut = 0,
    Immediate = 1,
}

impl PlaybackStop {
    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::BlendOut),
            1 => Some(Self::Immediate),
            _ => None,
        }
    }
}

/// One answer to a query by handle.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlaybackStatus {
    pub result: PlaybackResult,
    pub contribution: PlaybackContribution,
}

impl PlaybackStatus {
    pub const UNKNOWN: Self = Self {
        result: PlaybackResult::Unknown,
        contribution: PlaybackContribution::None,
    };
    /// A playback whose animator or entity no longer exists.
    pub const TARGET_LOST: Self = Self {
        result: PlaybackResult::TargetLost,
        contribution: PlaybackContribution::None,
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PlaybackRecord {
    handle: PlaybackHandle,
    owner: PlaybackOwner,
    result: PlaybackResult,
    contribution: PlaybackContribution,
    /// Order among terminal results, used for eviction. Zero while active.
    finish_order: u64,
    released: bool,
}

/// The next handle to issue. Issuing happens under read-only world access while
/// script commands are deferred, because the caller needs the handle before the
/// command applies.
#[derive(Debug)]
struct NextHandle(AtomicU64);

impl Clone for NextHandle {
    fn clone(&self) -> Self {
        Self(AtomicU64::new(self.load()))
    }
}

impl PartialEq for NextHandle {
    fn eq(&self, other: &Self) -> bool {
        self.load() == other.load()
    }
}

impl Eq for NextHandle {}

impl NextHandle {
    fn load(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

impl Serialize for NextHandle {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.load().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NextHandle {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(|next| Self(AtomicU64::new(next)))
    }
}

/// One record of a [`PlaybackTable`] as an inspector reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackEntry {
    pub handle: PlaybackHandle,
    pub owner: PlaybackOwner,
    pub result: PlaybackResult,
    pub contribution: PlaybackContribution,
}

/// Per-animator playback records, in handle order.
///
/// A result stays queryable until its handle or owner is released, or until
/// more than [`PLAYBACK_RESULT_RETENTION`] newer results have ended; after that
/// it reads [`PlaybackResult::Unknown`]. The table is plain data, so a snapshot
/// of it restores identities and results exactly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackTable {
    next: NextHandle,
    last_begun: u64,
    finished: u64,
    records: Vec<PlaybackRecord>,
    /// The latest results of released playbacks, oldest first. No query reads them: they let a
    /// reading learn how a playback it saw running ended once the table no longer describes it.
    reclaimed: Vec<(PlaybackHandle, PlaybackResult)>,
}

impl Default for PlaybackTable {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackTable {
    pub fn new() -> Self {
        Self {
            next: NextHandle(AtomicU64::new(1)),
            last_begun: 0,
            finished: 0,
            records: Vec::new(),
            reclaimed: Vec::new(),
        }
    }

    /// Reserve the identity of a playback whose request is about to be made.
    /// It reads [`PlaybackResult::Active`] until the request applies.
    pub fn issue(&self) -> PlaybackHandle {
        PlaybackHandle(self.next.0.fetch_add(1, Ordering::Relaxed))
    }

    /// Record that an issued playback's request reached the animator. False for
    /// a handle this table did not issue or has already seen.
    pub fn begin(&mut self, handle: PlaybackHandle, owner: PlaybackOwner) -> bool {
        if !handle.is_valid() || handle.0 >= self.next.load() || handle.0 <= self.last_begun {
            return false;
        }
        self.last_begun = handle.0;
        self.records.push(PlaybackRecord {
            handle,
            owner,
            result: PlaybackResult::Active,
            contribution: PlaybackContribution::None,
            finish_order: 0,
            released: false,
        });
        true
    }

    /// Record a terminal result. The first one wins; false for a later one.
    pub fn finish(&mut self, handle: PlaybackHandle, result: PlaybackResult) -> bool {
        debug_assert!(result.is_terminal());
        let Some(index) = self.index(handle) else {
            return false;
        };
        if self.records[index].result.is_terminal() {
            return false;
        }
        if self.records[index].released {
            self.records.remove(index);
            keep_reclaimed(&mut self.reclaimed, handle, result);
            return true;
        }
        self.finished += 1;
        self.records[index].result = result;
        self.records[index].finish_order = self.finished;
        self.evict();
        true
    }

    pub fn set_contribution(&mut self, handle: PlaybackHandle, contribution: PlaybackContribution) {
        if let Some(index) = self.index(handle) {
            self.records[index].contribution = contribution;
        }
    }

    /// Who began `handle`, or [`PlaybackOwner::NONE`] once nothing remembers it.
    pub fn owner(&self, handle: PlaybackHandle) -> PlaybackOwner {
        self.index(handle)
            .map_or(PlaybackOwner::NONE, |index| self.records[index].owner)
    }

    pub fn state(&self, handle: PlaybackHandle) -> PlaybackStatus {
        match self.index(handle).map(|index| &self.records[index]) {
            Some(record) if record.released => PlaybackStatus::UNKNOWN,
            Some(record) => PlaybackStatus {
                result: record.result,
                contribution: record.contribution,
            },
            None if handle.0 > self.last_begun && handle.0 < self.next.load() => PlaybackStatus {
                result: PlaybackResult::Active,
                contribution: PlaybackContribution::None,
            },
            None => PlaybackStatus::UNKNOWN,
        }
    }

    /// Give up a handle. Its result reads [`PlaybackResult::Unknown`] from now
    /// on. A running playback keeps playing, and no query reads how it ends.
    pub fn release(&mut self, handle: PlaybackHandle) {
        let Some(index) = self.index(handle) else {
            return;
        };
        if self.records[index].result.is_terminal() {
            let record = self.records.remove(index);
            keep_reclaimed(&mut self.reclaimed, handle, record.result);
        } else {
            self.records[index].released = true;
        }
    }

    /// Everything the table remembers, in handle order. A released playback is
    /// here until it ends: it still runs, though no query reads it.
    pub fn entries(&self) -> impl Iterator<Item = PlaybackEntry> + '_ {
        self.records.iter().map(|record| PlaybackEntry {
            handle: record.handle,
            owner: record.owner,
            result: record.result,
            contribution: record.contribution,
        })
    }

    /// Whether this playback's request applied and it has not ended, released
    /// or not.
    pub fn is_running(&self, handle: PlaybackHandle) -> bool {
        self.index(handle)
            .is_some_and(|index| !self.records[index].result.is_terminal())
    }

    /// Handles of the playbacks this owner started that have not ended yet.
    pub fn active_owned_by(
        &self,
        owner: PlaybackOwner,
    ) -> impl Iterator<Item = PlaybackHandle> + '_ {
        self.records
            .iter()
            .filter(move |record| record.owner == owner && !record.result.is_terminal())
            .map(|record| record.handle)
    }

    /// Release every handle this owner holds.
    pub fn release_owner(&mut self, owner: PlaybackOwner) {
        let reclaimed = &mut self.reclaimed;
        self.records.retain_mut(|record| {
            if record.owner != owner {
                return true;
            }
            record.released = true;
            if record.result.is_terminal() {
                keep_reclaimed(reclaimed, record.handle, record.result);
                return false;
            }
            true
        });
    }

    /// Whether decoded data could have been produced by this table.
    pub fn is_valid(&self) -> bool {
        let next = self.next.load();
        let mut terminal = 0;
        let mut orders = Vec::new();
        for record in &self.records {
            let is_terminal = record.result.is_terminal();
            if is_terminal {
                terminal += 1;
                orders.push(record.finish_order);
            }
            if !record.handle.is_valid()
                || record.handle.0 >= next
                || record.handle.0 > self.last_begun
                || record.result == PlaybackResult::Unknown
                || is_terminal == (record.finish_order == 0)
                || record.finish_order > self.finished
                || (is_terminal && record.released)
            {
                return false;
            }
        }
        orders.sort_unstable();
        next != 0
            && self.last_begun < next
            && terminal <= PLAYBACK_RESULT_RETENTION
            && self.reclaimed.len() <= PLAYBACK_RESULT_RETENTION
            && self.reclaimed.iter().all(|(handle, result)| {
                handle.is_valid() && handle.0 <= self.last_begun && result.is_terminal()
            })
            && orders.windows(2).all(|pair| pair[0] < pair[1])
            && self
                .records
                .windows(2)
                .all(|pair| pair[0].handle < pair[1].handle)
    }

    pub fn next_id(&self) -> u64 {
        self.next.load()
    }

    fn index(&self, handle: PlaybackHandle) -> Option<usize> {
        self.records
            .binary_search_by_key(&handle, |record| record.handle)
            .ok()
    }

    fn evict(&mut self) {
        let terminal = || self.records.iter().filter(|r| r.result.is_terminal());
        if terminal().count() <= PLAYBACK_RESULT_RETENTION {
            return;
        }
        let oldest = terminal().map(|record| record.finish_order).min();
        self.records
            .retain(|record| !record.result.is_terminal() || Some(record.finish_order) != oldest);
    }
}

fn keep_reclaimed(
    reclaimed: &mut Vec<(PlaybackHandle, PlaybackResult)>,
    handle: PlaybackHandle,
    result: PlaybackResult,
) {
    if reclaimed.len() == PLAYBACK_RESULT_RETENTION {
        reclaimed.remove(0);
    }
    reclaimed.push((handle, result));
}

#[cfg(test)]
#[path = "tests/playback/mod.rs"]
mod tests;
