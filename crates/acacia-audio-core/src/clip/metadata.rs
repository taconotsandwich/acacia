use crate::memory::AudioMemoryInternal;
use serde::{Deserialize, Serialize};

/// A source-frame cue. WAV labels and notes are decoded as UTF-8 with replacement
/// for invalid bytes; arbitrary legacy code pages are not inferred.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AudioCue {
    pub id: u32,
    pub frame: u64,
    pub label: String,
    pub note: String,
}

impl AudioCue {
    /// Replaces [`Self::id`].
    pub fn with_id(mut self, id: u32) -> Self {
        self.id = id;
        self
    }

    /// Replaces [`Self::frame`].
    pub fn with_frame(mut self, frame: u64) -> Self {
        self.frame = frame;
        self
    }

    /// Replaces [`Self::label`].
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Replaces [`Self::note`].
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
}

/// Sampler metadata. Importing a loop does not enable looping during playback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AudioSampleLoop {
    pub id: u32,
    /// WAV loop type: 0 forward, 1 alternating, 2 backward; other values are
    /// preserved for applications that understand the originating sampler.
    pub kind: u32,
    pub start: u64,
    /// Exclusive source-frame endpoint, converted from WAV's inclusive endpoint.
    pub end: u64,
    /// Fractional sample offset in units of 1 / 2^32.
    pub fraction: u32,
    /// Zero denotes infinite sustain; otherwise the requested repetition count.
    pub play_count: u32,
}

impl AudioSampleLoop {
    /// Replaces [`Self::id`].
    pub fn with_id(mut self, id: u32) -> Self {
        self.id = id;
        self
    }

    /// Replaces [`Self::kind`].
    pub fn with_kind(mut self, kind: u32) -> Self {
        self.kind = kind;
        self
    }

    /// Replaces [`Self::start`].
    pub fn with_start(mut self, start: u64) -> Self {
        self.start = start;
        self
    }

    /// Replaces [`Self::end`].
    pub fn with_end(mut self, end: u64) -> Self {
        self.end = end;
        self
    }

    /// Replaces [`Self::fraction`].
    pub fn with_fraction(mut self, fraction: u32) -> Self {
        self.fraction = fraction;
        self
    }

    /// Replaces [`Self::play_count`].
    pub fn with_play_count(mut self, play_count: u32) -> Self {
        self.play_count = play_count;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioClipMetadata {
    #[serde(default)]
    pub ambisonic_format: Option<crate::AudioAmbisonicFormat>,
    #[serde(default)]
    pub speaker_layout: Option<crate::AudioSpeakerLayout>,
    /// Ordered by source frame, then identifier.
    pub cues: Vec<AudioCue>,
    /// Stored in the sampler's original loop order.
    pub loops: Vec<AudioSampleLoop>,
}

impl AudioClipMetadata {}

pub trait AudioClipMetadataInternal: Sized {
    fn prepared_default(memory: &crate::AudioMemory) -> Result<std::sync::Arc<Self>, crate::AudioError>;
    fn storage_bytes(&self) -> Result<u64, crate::AudioError>;
}

impl AudioClipMetadataInternal for AudioClipMetadata {
    fn prepared_default(memory: &crate::AudioMemory) -> Result<std::sync::Arc<Self>, crate::AudioError> {
        memory.allocate_metadata(
            crate::memory::arc_storage_bytes::<Self>() as u64,
            || Ok(Self::default()),
        )
    }

    fn storage_bytes(&self) -> Result<u64, crate::AudioError> {
        let mut bytes = crate::memory::arc_storage_bytes::<Self>() as u64;
        let mut add = |count: usize, width: usize| {
            bytes = (count as u64)
                .checked_mul(width as u64)
                .and_then(|amount| bytes.checked_add(amount))
                .ok_or(crate::AudioError::InvalidParameter {
                    name: "clip metadata",
                    reason: "storage size exceeds the addressable range",
                })?;
            Ok::<(), crate::AudioError>(())
        };
        add(self.cues.capacity(), size_of::<AudioCue>())?;
        add(self.loops.capacity(), size_of::<AudioSampleLoop>())?;
        for cue in &self.cues {
            add(cue.label.capacity(), 1)?;
            add(cue.note.capacity(), 1)?;
        }
        if let Some(layout) = &self.speaker_layout {
            add(layout.storage_bytes(), 1)?;
        }
        Ok(bytes)
    }
}
