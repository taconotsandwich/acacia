use super::MidiMessage;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

pub mod cursor;
#[cfg(feature = "test-support")]
pub mod read;
#[cfg(not(feature = "test-support"))]
mod read;
#[cfg(feature = "test-support")]
pub mod timeline;
#[cfg(not(feature = "test-support"))]
pub(crate) mod timeline;
pub use timeline::{MidiFileTimedEvent, MidiFileTimeline, MidiFileTimelineInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MidiFileFormat {
    SingleTrack,
    SimultaneousTracks,
    IndependentSequences,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MidiFrameRate {
    Fps24,
    Fps25,
    DropFrame30,
    Fps30,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MidiFileDivision {
    TicksPerQuarter(u16),
    /// Ticks count parts of a video frame, whatever the tempo.
    TimeCode {
        frame_rate: MidiFrameRate,
        ticks_per_frame: u8,
    },
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct MidiFileOptions {
    pub max_bytes: u32,
    pub max_events: u32,
    pub max_tracks: u16,
}

impl MidiFileOptions {
    /// Replaces [`Self::max_bytes`].
    pub fn with_max_bytes(mut self, max_bytes: u32) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Replaces [`Self::max_events`].
    pub fn with_max_events(mut self, max_events: u32) -> Self {
        self.max_events = max_events;
        self
    }

    /// Replaces [`Self::max_tracks`].
    pub fn with_max_tracks(mut self, max_tracks: u16) -> Self {
        self.max_tracks = max_tracks;
        self
    }
}

impl Default for MidiFileOptions {
    fn default() -> Self {
        Self {
            max_bytes: 67_108_864,
            max_events: 1_048_576,
            max_tracks: 1024,
        }
    }
}

impl Validate for MidiFileOptions {
    fn validate(&self) -> Result<(), AudioError> {
        if !(14..=67_108_864).contains(&self.max_bytes)
            || !(1..=1_048_576).contains(&self.max_events)
            || self.max_tracks == 0
        {
            return Err(invalid(
                "limits require 14..=67108864 bytes, 1..=1048576 events and at least one track",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MidiFileEventKind {
    Channel(MidiMessage),
    /// Data is the exact packet payload. F0 events transmit an F0 before it;
    /// F7 continuation/escape events transmit only the payload. A packet need
    /// not contain a complete MIDI message, and its timing must be preserved.
    SystemExclusive {
        starts_message: bool,
        data: Box<[u8]>,
    },
    /// Includes unknown metadata and uninterpreted text bytes.
    Meta {
        kind: u8,
        data: Box<[u8]>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct MidiFileEvent {
    /// Ticks from the start of the track.
    pub tick: u64,
    pub kind: MidiFileEventKind,
}

/// What a MIDI file holds, without its events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiFileInfo {
    pub format: MidiFileFormat,
    pub division: MidiFileDivision,
    pub track_count: u16,
    /// The sequences `MidiFile::create_timeline` accepts.
    pub sequence_count: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiFileTrackInfo {
    /// Includes silence preceding the mandatory end-of-track event.
    pub duration_ticks: u64,
    pub event_count: u32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MidiFileTrack {
    events: Vec<MidiFileEvent>,
}

impl MidiFileTrack {
    pub fn events(&self) -> &[MidiFileEvent] {
        &self.events
    }

    /// Includes silence preceding the mandatory end-of-track event.
    pub fn duration_ticks(&self) -> u64 {
        self.events.last().map_or(0, |event| event.tick)
    }
}

#[derive(Debug, Clone)]
pub struct MidiFile {
    format: MidiFileFormat,
    division: MidiFileDivision,
    pub(crate) tracks: Arc<Storage<MidiFileTrack>>,
}
#[derive(Debug)]
pub(crate) struct Storage<T> {
    values: Vec<T>,
    reservation: MemoryReservation,
}

impl<T> std::ops::Deref for Storage<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.values
    }
}

impl MidiFile {
    /// Parse Standard MIDI File formats 0, 1 and 2 with bounded allocation.
    /// Header extensions and unknown chunks/metadata are forward-readable.
    pub fn parse(memory: &AudioMemory, bytes: &[u8], options: MidiFileOptions) -> Result<Self, AudioError> {
        read::parse(memory, bytes, options)
    }

    pub fn info(&self) -> MidiFileInfo {
        let track_count = self.tracks.len() as u16;
        MidiFileInfo {
            format: self.format,
            division: self.division,
            track_count,
            sequence_count: if self.format == MidiFileFormat::IndependentSequences {
                track_count
            } else {
                1
            },
        }
    }

    pub fn get_track(&self, track: u16) -> Result<MidiFileTrackInfo, AudioError> {
        let track = self.track_at(track)?;
        Ok(MidiFileTrackInfo {
            duration_ticks: track.duration_ticks(),
            event_count: track.events.len() as u32,
        })
    }

    /// An event of a track, in the order the file holds them.
    pub fn get_event(&self, track: u16, index: u32) -> Result<&MidiFileEvent, AudioError> {
        self.track_at(track)?
            .events
            .get(index as usize)
            .ok_or_else(|| invalid("track or event index is outside the file"))
    }

    fn track_at(&self, track: u16) -> Result<&MidiFileTrack, AudioError> {
        self.tracks
            .get(usize::from(track))
            .ok_or_else(|| invalid("track or event index is outside the file"))
    }

    /// Produce sample offsets relative to the chosen sequence's start.
    /// Format 1 uses track zero's conductor tempo; format 2 selects one
    /// independent track. SMPTE offsets remain metadata for external sync.
    pub fn create_timeline(&self, sequence: u16, sample_rate: u32) -> Result<MidiFileTimeline, AudioError> {
        timeline::build(self, sequence, sample_rate)
    }
}

pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "MIDI file",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/file.rs"]
mod tests;
