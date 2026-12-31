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
    AudioWaveform,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AudioVoiceId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AudioEventId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioBusId(pub u32);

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VcaId(pub u32);

/// What a voice is worth when the mixer runs out of voices; a higher value is
/// kept longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AudioPriority(pub u8);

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

/// The C ABI passes a bus by its raw value.
impl From<u32> for AudioBusId {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

/// The C ABI passes a priority by its raw value.
impl From<u8> for AudioPriority {
    fn from(value: u8) -> Self {
        Self(value)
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
