use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

use super::ClipTracks;

#[cfg(any(feature = "authoring", test))]
mod bake;
#[cfg(any(feature = "authoring", test))]
pub use bake::{BakedClipSegment, SegmentedClip};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipStreamingSettings {
    pub enabled: bool,
    pub segment_seconds: f32,
}

impl Default for ClipStreamingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            segment_seconds: 1.0,
        }
    }
}

impl ClipStreamingSettings {
    pub fn validate(&self) -> Result<(), ClipStreamError> {
        if !self.segment_seconds.is_finite() || self.segment_seconds <= 0.0 {
            return Err(ClipStreamError::Invalid(
                "streaming.segment_seconds must be positive and finite".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClipTrackStorage {
    Resident(ClipTracks),
    Segmented(ClipSegmentIndex),
}

impl Default for ClipTrackStorage {
    fn default() -> Self {
        Self::Resident(ClipTracks::default())
    }
}

impl ClipTrackStorage {
    pub fn resident(&self) -> Result<&ClipTracks, ClipStreamError> {
        match self {
            Self::Resident(tracks) => Ok(tracks),
            Self::Segmented(_) => Err(ClipStreamError::NotResident),
        }
    }

    pub fn resident_mut(&mut self) -> Result<&mut ClipTracks, ClipStreamError> {
        match self {
            Self::Resident(tracks) => Ok(tracks),
            Self::Segmented(_) => Err(ClipStreamError::NotResident),
        }
    }

    pub fn track_count(&self) -> usize {
        match self {
            Self::Resident(tracks) => tracks.bones.len() + tracks.morphs.len(),
            Self::Segmented(index) => index.track_count as usize,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipSegmentIndex {
    pub(crate) track_count: u32,
    pub(crate) segments: Vec<ClipSegmentRef>,
}

impl ClipSegmentIndex {
    pub fn segments(&self) -> &[ClipSegmentRef] {
        &self.segments
    }

    pub fn at(&self, wrapped_time: f32) -> Option<&ClipSegmentRef> {
        if !wrapped_time.is_finite() {
            return None;
        }
        let index = self
            .segments
            .partition_point(|segment| segment.end <= wrapped_time);
        self.segments
            .get(index.min(self.segments.len().saturating_sub(1)))
            .filter(|segment| wrapped_time >= segment.start && wrapped_time <= segment.end)
    }

    pub(crate) fn validate(&self, duration: f32) -> Result<(), ClipStreamError> {
        if self.segments.is_empty() || self.segments.len() > u16::MAX as usize {
            return Err(ClipStreamError::Invalid("invalid segment count".into()));
        }
        let mut end = 0.0f32;
        let mut ids = HashSet::new();
        for segment in &self.segments {
            if segment.id == AssetId::NIL
                || !ids.insert(segment.id)
                || segment.start.to_bits() != end.to_bits()
                || !segment.end.is_finite()
                || segment.end <= segment.start
            {
                return Err(ClipStreamError::Invalid(
                    "segment table must cover the clip exactly once in order".into(),
                ));
            }
            end = segment.end;
        }
        if end.to_bits() != duration.to_bits() {
            return Err(ClipStreamError::Invalid(
                "segment table duration differs from the clip".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipSegmentRef {
    pub id: AssetId,
    pub start: f32,
    pub end: f32,
    pub(crate) content_hash: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipSegment {
    magic: u32,
    version: u16,
    start: f32,
    end: f32,
    pub(crate) tracks: ClipTracks,
    #[serde(skip)]
    pub(crate) content_hash: u128,
    #[serde(skip)]
    pub(crate) byte_count: u64,
}

impl acacia_core::Resource for ClipSegment {}
impl acacia_core::Asset for ClipSegment {
    const TYPE_NAME: &'static str = "acacia.animation3d.clipsegment";
}

impl ClipSegment {
    pub fn tracks(&self) -> &ClipTracks {
        &self.tracks
    }

    pub(crate) fn matches(&self, reference: &ClipSegmentRef) -> bool {
        self.start.to_bits() == reference.start.to_bits()
            && self.end.to_bits() == reference.end.to_bits()
            && self.content_hash == reference.content_hash
    }

    fn validate(&self) -> Result<(), ClipStreamError> {
        if self.magic != 0x414e_5347 || self.version != 2 {
            return Err(ClipStreamError::Invalid(
                "unsupported clip segment header".into(),
            ));
        }
        if !self.start.is_finite()
            || !self.end.is_finite()
            || self.start < 0.0
            || self.end <= self.start
        {
            return Err(ClipStreamError::Invalid(
                "invalid clip segment time range".into(),
            ));
        }
        self.tracks.validate()
    }
}

pub struct ClipSegmentLoader;

impl AssetLoader for ClipSegmentLoader {
    type Asset = ClipSegment;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let mut segment: ClipSegment = crate::asset_codec::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        segment
            .validate()
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        segment.content_hash = xxhash_rust::xxh3::xxh3_128(bytes);
        segment.byte_count = bytes.len() as u64;
        Ok(segment)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum ClipStreamError {
    #[error("segmented clip curves require an asset-backed sampling context")]
    NotResident,
    #[error("invalid animation streaming data: {0}")]
    Invalid(String),
}

#[cfg(test)]
#[path = "../tests/clip/streaming.rs"]
mod tests;
