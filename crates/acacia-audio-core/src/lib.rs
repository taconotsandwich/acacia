//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.
//!
//! The foundation of Acacia's audio crates: voice, bus and VCA ids, the
//! audio error type, memory accounting against the shared budget, speaker
//! layouts and channel matrices, clips, and sample-rate conversion.
//!
//! Everything else in audio builds on these types. This crate must not depend
//! on any other audio crate, on a device or platform API, or on the ECS.

pub mod channels;
pub mod clip;
pub mod concurrency;
pub mod engine;
pub mod error;
pub mod memory;
pub mod render_limits;
pub mod render_state;
pub mod resample;
pub mod snapshot_cover;
pub mod units;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

use serde::{Deserialize, Serialize};
use std::fmt;

pub use channels::{
    AudioAmbisonicFormat, AudioChannelMixMatrix, AudioSpeaker, AudioSpeakerLayout, MAX_AUDIO_CHANNELS,
    PreparedMixMatrix,
};
pub use clip::generated::WaveformInternal;
pub use clip::{
    AudioClip, AudioClipData, AudioClipLoadType, AudioClipMetadata, AudioCodec, AudioCue, AudioSampleLoop,
    AudioWaveform, RuntimeAudioClip,
};
pub use concurrency::AudioConcurrencyOptions;
pub use error::{AudioError, AudioInputPermission, GraphError};
pub use memory::samples::AudioSampleMemory;
pub use memory::{AudioMemory, AudioMemoryCategory, AudioMemoryUsage};
pub use render_limits::RenderLimits;
pub use render_state::AudioRenderState;
pub use resample::PreparedResampleHistory;
pub use snapshot_cover::SnapshotCover;
pub use validation::{validate_clip, validate_render_format};

/// A playing voice, which only the mixer gives out. Its [`Display`](fmt::Display)
/// text holds the same number as the C# `AudioVoiceId.Value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AudioVoiceId(u32);

/// A playing audio event, which only the audio events give out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AudioEventId(u32);

/// A bus of the project's mixer. The mixer finds one by its name; the default
/// buses are the constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioBusId(u32);

impl AudioBusId {
    /// Root master output bus.
    pub const MASTER: Self = Self(0);
    /// Default music bus.
    pub const MUSIC: Self = Self(1);
    /// Default sound-effects bus.
    pub const SFX: Self = Self(2);
    /// Default voice/dialogue bus.
    pub const VOICE: Self = Self(3);
    /// Default user-interface bus.
    pub const UI: Self = Self(4);
}

/// A VCA of the project's mixer, which finds one by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioVcaId(u32);

/// A game object registered with the audio events. An id is never given out
/// twice, so a released one stays stale for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AudioOwnerId(u64);

/// What a voice is worth when the mixer runs out of voices; a higher value is
/// kept longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AudioPriority(u8);

impl AudioPriority {
    pub const fn new(value: u8) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u8 {
        self.0
    }
}

impl Default for AudioPriority {
    fn default() -> Self {
        Self(128)
    }
}

impl fmt::Display for AudioVoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AudioVoiceId({})", self.0)
    }
}

impl fmt::Display for AudioBusId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AudioBusId({})", self.0)
    }
}

impl fmt::Display for AudioVcaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AudioVcaId({})", self.0)
    }
}

impl fmt::Display for AudioOwnerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AudioOwnerId({})", self.0)
    }
}

impl engine::RawId for AudioEventId {
    type Raw = u32;

    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    fn raw(self) -> u32 {
        self.0
    }
}

impl engine::RawId for AudioOwnerId {
    type Raw = u64;

    fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    fn raw(self) -> u64 {
        self.0
    }
}

impl engine::RawId for AudioVoiceId {
    type Raw = u32;

    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    fn raw(self) -> u32 {
        self.0
    }
}

impl engine::RawId for AudioBusId {
    type Raw = u32;

    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    fn raw(self) -> u32 {
        self.0
    }
}

impl engine::RawId for AudioVcaId {
    type Raw = u32;

    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    fn raw(self) -> u32 {
        self.0
    }
}

pub use channels::matrix::ChannelMixMatrixInternal;
pub use clip::metadata::AudioClipMetadataInternal;
pub use resample::history::PreparedResampleHistoryInternal;

pub use channels::SpeakerLayoutInternal;
pub use channels::ambisonics::AmbisonicFormatInternal;

pub mod wav_format;
#[cfg(feature = "wav")]
mod wav_metadata;
#[cfg(feature = "wav")]
pub use wav_metadata::WavMetadataInternal;

pub use error::GraphErrorInternal;

pub mod validation;

#[cfg(test)]
#[path = "tests/ids.rs"]
mod id_tests;
