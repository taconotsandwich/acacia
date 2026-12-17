use crate::clip_source::AnimationClipSource;
use crate::motion_matching::features::MotionFeatureSchema;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

/// 64-bit bitmask for up to 64 annotation categories.
pub type TagMask = u64;

/// Layout and feature-encoding revision. Databases baked with any other
/// revision are rejected and must be re-baked.
const FORMAT_VERSION: u32 = 0;

/// Pre-processed motion matching database. Asset type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionDatabase {
    format_version: u32,
    #[doc(hidden)]
    pub schema: MotionFeatureSchema,
    #[doc(hidden)]
    pub clips: Vec<AnimationClipSource>,
    /// Normalized frame features, `frame_count * schema.dimension()` values, frame after frame.
    #[doc(hidden)]
    pub features: Vec<f32>,
    pub(crate) clip_indices: Vec<u16>,
    #[doc(hidden)]
    pub clip_times: Vec<f32>,
    #[doc(hidden)]
    pub tags: Vec<TagMask>,
    pub(crate) tag_names: Vec<String>,
    #[doc(hidden)]
    pub sample_rate: f32,
    #[doc(hidden)]
    pub frame_count: u32,
}

impl acacia_core::Resource for MotionDatabase {}
impl Asset for MotionDatabase {
    const TYPE_NAME: &'static str = "acacia.animation3d.motiondatabase";
}

pub struct MotionDatabaseLoader;

impl AssetLoader for MotionDatabaseLoader {
    type Asset = MotionDatabase;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<MotionDatabase, AssetError> {
        let database = MotionDatabase::decode(bytes)?;
        if database.schema.skeleton_id != AssetId::NIL {
            ctx.add_dependency(database.schema.skeleton_id);
        }
        for clip in &database.clips {
            for asset in clip.dependencies() {
                if asset != AssetId::NIL {
                    ctx.add_dependency(asset);
                }
            }
        }
        Ok(database)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl MotionDatabase {
    #[doc(hidden)]
    pub fn new(schema: MotionFeatureSchema, sample_rate: f32) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            schema,
            clips: Vec::new(),
            features: Vec::new(),
            clip_indices: Vec::new(),
            clip_times: Vec::new(),
            tags: Vec::new(),
            tag_names: Vec::new(),
            sample_rate,
            frame_count: 0,
        }
    }

    /// The encoded features of one frame.
    #[doc(hidden)]
    pub fn frame(&self, index: usize) -> Option<&[f32]> {
        let dimension = self.schema.dimension();
        let start = index.checked_mul(dimension)?;
        self.features.get(start..start.checked_add(dimension)?)
    }

    /// Get the tag mask bit for a named tag. Returns None if not found.
    pub(crate) fn tag_bit(&self, name: &str) -> Option<u32> {
        self.tag_names.iter().position(|n| n == name).map(|i| i as u32)
    }

    fn decode(bytes: &[u8]) -> Result<Self, AssetError> {
        let stale = |detail: String| {
            AssetError::Deserialize(format!(
                "{} has an unsupported layout ({detail}); re-bake the motion database",
                Self::TYPE_NAME
            ))
        };
        let database: Self = crate::asset_codec::decode(bytes).map_err(|err| stale(err.to_string()))?;
        if database.format_version != FORMAT_VERSION {
            return Err(stale(format!(
                "format version {}, expected {FORMAT_VERSION}",
                database.format_version
            )));
        }
        database
            .validate()
            .map_err(|reason| AssetError::Deserialize(format!("invalid {}: {reason}", Self::TYPE_NAME)))?;
        Ok(database)
    }

    fn validate(&self) -> Result<(), &'static str> {
        self.schema.validate()?;
        let frames = self.frame_count as usize;
        if [self.clip_indices.len(), self.clip_times.len(), self.tags.len()]
            .iter()
            .any(|length| *length != frames)
        {
            return Err("per-frame arrays do not match the frame count");
        }
        if frames.checked_mul(self.schema.dimension()) != Some(self.features.len()) {
            return Err("feature count does not match the frame count and schema dimension");
        }
        if self.clip_indices.iter().any(|clip| *clip as usize >= self.clips.len()) {
            return Err("a frame references a missing clip");
        }
        if !self.sample_rate.is_finite()
            || self.sample_rate <= 0.0
            || self
                .features
                .iter()
                .chain(&self.clip_times)
                .any(|value| !value.is_finite())
        {
            return Err("sample rate, frame times and features must be finite");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/motion_matching/database/mod.rs"]
mod tests;
