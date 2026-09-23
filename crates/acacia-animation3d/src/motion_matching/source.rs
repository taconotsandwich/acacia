//! The authored `.acaciadata` a motion database is baked from on import.

use acacia_core::{Asset, AssetId};
use serde::{Deserialize, Serialize};

use crate::clip_source::ClipSource;
use crate::motion_matching::builder::{MotionDatabaseBuildConfig, MotionDatabaseBuildError};
use crate::motion_matching::database::MotionDatabase;

pub const MOTION_DATABASE_SOURCE_SCHEMA: &str = "acacia.motion_database.v1";

/// The skeleton a database is baked for, its clips and its feature settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionDatabaseSource {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    pub skeleton: AssetId,
    pub config: MotionDatabaseBuildConfig,
    pub clips: Vec<MotionDatabaseClip>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionDatabaseClip {
    pub clip_id: AssetId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retarget: Option<MotionDatabaseRetarget>,
}

/// A retarget map and the skeleton it converts from. The source skeleton is
/// authored next to the map so import analysis can declare it without reading
/// the compiled map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionDatabaseRetarget {
    pub map: AssetId,
    pub source_skeleton: AssetId,
}

impl MotionDatabaseSource {
    pub fn new(
        skeleton: AssetId,
        config: MotionDatabaseBuildConfig,
        clips: Vec<MotionDatabaseClip>,
    ) -> Self {
        Self {
            type_name: MotionDatabase::TYPE_NAME.into(),
            schema: MOTION_DATABASE_SOURCE_SCHEMA.into(),
            skeleton,
            config,
            clips,
        }
    }

    pub fn validate_header(&self) -> Result<(), MotionDatabaseBuildError> {
        if self.type_name != MotionDatabase::TYPE_NAME
            || self.schema != MOTION_DATABASE_SOURCE_SCHEMA
        {
            return Err(MotionDatabaseBuildError::Header);
        }
        Ok(())
    }

    /// Every asset a bake of this source reads, possibly repeated.
    pub fn dependencies(&self) -> impl Iterator<Item = AssetId> + '_ {
        std::iter::once(self.skeleton).chain(self.clips.iter().flat_map(|clip| {
            std::iter::once(clip.clip_id).chain(
                clip.retarget
                    .into_iter()
                    .flat_map(|retarget| [retarget.map, retarget.source_skeleton]),
            )
        }))
    }
}

impl MotionDatabaseClip {
    /// The reference the baked database keeps for runtime sampling.
    pub fn clip_source(self) -> ClipSource {
        ClipSource {
            clip_id: self.clip_id,
            retarget_map: self.retarget.map(|retarget| retarget.map),
        }
    }
}
