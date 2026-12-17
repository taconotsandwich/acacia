use super::MidiMessage;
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
pub use timeline::{MidiFileTimedEvent, MidiFileTimeline};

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
    #[doc(hidden)]
    TicksPerQuarter(u16),
    #[doc(hidden)]
    TimeCode {
        frame_rate: MidiFrameRate,
        ticks_per_frame: u8,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct MidiFileOptions {
    pub max_bytes: u32,
    pub max_events: u32,
    pub max_tracks: u16,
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

impl MidiFileOptions {
    #[doc(hidden)]
    pub fn validate(self) -> Result<(), AudioError> {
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
pub struct MidiFileEvent {
    #[doc(hidden)]
    pub tick: u64,
    #[doc(hidden)]
    pub kind: MidiFileEventKind,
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
    tracks: Arc<Storage<MidiFileTrack>>,
}
#[derive(Debug)]
struct Storage<T> {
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

    #[doc(hidden)]
    pub fn format(&self) -> MidiFileFormat {
        self.format
    }

    #[doc(hidden)]
    pub fn division(&self) -> MidiFileDivision {
        self.division
    }

    #[doc(hidden)]
    pub fn tracks(&self) -> &[MidiFileTrack] {
        &self.tracks
    }

    #[doc(hidden)]
    pub fn sequence_count(&self) -> u16 {
        if self.format == MidiFileFormat::IndependentSequences {
            self.tracks.len() as u16
        } else {
            1
        }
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
