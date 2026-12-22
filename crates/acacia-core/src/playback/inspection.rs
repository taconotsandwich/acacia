//! What an inspector reads about running playbacks: one row per playback and a
//! bounded record of what happened to them. Every animator answers in this
//! form, so a reader decodes it without depending on the animator's crate.

use alloc::string::String;
use alloc::vec::Vec;
use core::num::NonZeroUsize;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackTable};
use crate::asset_id::AssetId;
use crate::{OverflowPolicy, RingBuffer};

/// The name sprite animators answer inspection under, with rows and history in
/// the form below. Named here because a reader needs no more of their crate.
pub const SPRITE_PLAYBACK_INSPECTION_DOMAIN: &str = "acacia.animation2d";
/// How many events one history keeps before dropping the oldest.
pub const PLAYBACK_HISTORY_CAPACITY: usize = 256;
/// The type name of an encoded `Vec<PlaybackRow>`.
pub const PLAYBACK_ROWS_PAYLOAD: &str = "acacia.playback.rows";
/// The type name of an encoded `Vec<PlaybackHistoryEntry>`.
pub const PLAYBACK_HISTORY_PAYLOAD: &str = "acacia.playback.history";

/// Where a playback stands in what the animator shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackPhase {
    /// Requested, waiting for the animator's next evaluation or for the
    /// playback it follows.
    Queued,
    BlendIn,
    Playing,
    Paused,
    /// Its asset ended and its last pose still shows.
    Holding,
    BlendOut,
    /// Nothing of it shows any more.
    Ended,
}

/// One playback at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackRow {
    pub handle: PlaybackHandle,
    pub owner: PlaybackOwner,
    /// What it plays: a clip, or the graph when no single clip is its pose.
    pub asset: Option<AssetId>,
    /// The graph node showing it, as the graph's own node id. `None` when it
    /// does not play through a graph node.
    pub source_node: Option<u32>,
    /// Seconds into `asset`, when one clock describes it.
    pub time: Option<f32>,
    /// How far through its current pass it is, in 0..=1.
    pub progress: Option<f32>,
    pub phase: PlaybackPhase,
    pub result: PlaybackResult,
    pub contribution: PlaybackContribution,
}

impl PlaybackTable {
    /// What `previous` saw running that has ended and been released since. The table no longer
    /// describes those, so each is its last reading with the result it ended on, for one reading.
    pub fn reclaimed_since<'a>(&'a self, previous: &'a [PlaybackRow]) -> impl Iterator<Item = PlaybackRow> + 'a {
        previous
            .iter()
            .filter(|row| !row.result.is_terminal())
            .filter_map(|row| {
                let (_, result) = self.reclaimed.iter().find(|(handle, _)| *handle == row.handle)?;
                Some(PlaybackRow {
                    phase: PlaybackPhase::Ended,
                    result: *result,
                    contribution: PlaybackContribution::None,
                    ..row.clone()
                })
            })
    }
}

/// Something that happened to a playback or to the animator that ran it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackHistoryEvent {
    Started {
        handle: PlaybackHandle,
        owner: PlaybackOwner,
        asset: Option<AssetId>,
    },
    /// Completed, cancelled, interrupted, rejected or lost, as `result` says.
    /// [`PlaybackResult::Unknown`] is one whose result was evicted before a
    /// reading learned it, or that never had one.
    Ended {
        handle: PlaybackHandle,
        result: PlaybackResult,
    },
    TransitionStarted {
        channel: u32,
        from: String,
        to: String,
    },
    /// A new transition to `to` cut short the one that was entering `from`.
    TransitionInterrupted {
        channel: u32,
        from: String,
        to: String,
    },
    TransitionFinished {
        channel: u32,
        state: String,
    },
    /// The animator left the world.
    TornDown,
}

/// One event, in the order and on the frame it was seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackHistoryEntry {
    /// Counts every event ever recorded, so a gap at the front says how many
    /// were dropped.
    pub sequence: u64,
    pub frame: u64,
    pub entity: Uuid,
    pub event: PlaybackHistoryEvent,
}

const HISTORY_LIMIT: NonZeroUsize = NonZeroUsize::new(PLAYBACK_HISTORY_CAPACITY).unwrap();

/// The latest [`PLAYBACK_HISTORY_CAPACITY`] events.
#[derive(Debug, Clone)]
pub struct PlaybackHistory {
    next_sequence: u64,
    entries: RingBuffer<PlaybackHistoryEntry>,
}

impl Default for PlaybackHistory {
    fn default() -> Self {
        Self {
            next_sequence: 0,
            entries: RingBuffer::new(HISTORY_LIMIT, OverflowPolicy::OverwriteOldest),
        }
    }
}

impl PlaybackHistory {
    pub fn push(&mut self, frame: u64, entity: Uuid, event: PlaybackHistoryEvent) {
        let entry = PlaybackHistoryEntry {
            sequence: self.next_sequence,
            frame,
            entity,
            event,
        };
        // A full history drops its oldest entry, so the push always lands.
        let _ = self.entries.push(entry);
        self.next_sequence += 1;
    }

    /// Oldest first.
    pub fn entries(&self) -> Vec<PlaybackHistoryEntry> {
        (0..self.entries.len())
            .map(|index| self.entries[index].clone())
            .collect()
    }

    /// Record how an animator's playbacks changed between two readings.
    pub fn observe(&mut self, frame: u64, entity: Uuid, previous: &[PlaybackRow], current: &[PlaybackRow]) {
        for row in current {
            let before = previous.iter().find(|before| before.handle == row.handle);
            if before.is_none() {
                self.push(
                    frame,
                    entity,
                    PlaybackHistoryEvent::Started {
                        handle: row.handle,
                        owner: row.owner,
                        asset: row.asset,
                    },
                );
            }
            if row.result.is_terminal() && !before.is_some_and(|row| row.result.is_terminal()) {
                self.push(
                    frame,
                    entity,
                    PlaybackHistoryEvent::Ended {
                        handle: row.handle,
                        result: row.result,
                    },
                );
            }
        }
        for row in previous {
            if !row.result.is_terminal() && !current.iter().any(|now| now.handle == row.handle) {
                self.push(
                    frame,
                    entity,
                    PlaybackHistoryEvent::Ended {
                        handle: row.handle,
                        result: PlaybackResult::Unknown,
                    },
                );
            }
        }
    }

    /// Record that an animator left the world: what it still ran is lost.
    pub fn observe_gone(&mut self, frame: u64, entity: Uuid, previous: &[PlaybackRow]) {
        for row in previous {
            if !row.result.is_terminal() {
                self.push(
                    frame,
                    entity,
                    PlaybackHistoryEvent::Ended {
                        handle: row.handle,
                        result: PlaybackResult::TargetLost,
                    },
                );
            }
        }
        self.push(frame, entity, PlaybackHistoryEvent::TornDown);
    }
}
