//! What a project may say about how its video is imported.
//!
//! Only the settings that mean something without a transcoder live here. The
//! importer preserves the source container, so *how* a clip is re-encoded --
//! which track to keep, whether to strip the soundtrack, what to downscale to
//! -- has nothing to act on yet, and a setting whose value changes nothing is
//! worse than one that does not exist: a project would author it and get no
//! effect, with no way to tell that from a bug.
//!
//! What is meaningful today is what the importer already decides: how hard to
//! look at a source, whether to refuse a profile no engine backend can play,
//! and where the resource ceilings sit. The last of those is what makes
//! [`VideoLimits`] a project's answer rather than a constant.

use acacia_asset::{
    AssetRegistryError, ImporterSettingField, ImporterSettingType, ImporterSettingValue,
    ImporterSettings, ImporterSettingsSchema,
};
use serde::Deserialize;

use crate::video_limits::VideoLimits;

/// How much of a source the importer reads before accepting it.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VideoValidation {
    /// Decode every packet. What the importer has always done, and the only
    /// setting that catches a container whose headers are fine and whose
    /// payload is damaged.
    #[default]
    Full,
    /// Read the headers and stop. The limits and the profile refusal both
    /// answer from the headers alone, so this keeps every refusal below and
    /// skips only the full decode -- which on a long clip is the whole cost of
    /// the import.
    Header,
}

/// A project's answers, already validated against [`video_import_settings_schema`].
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VideoImportSettings {
    pub validation: VideoValidation,
    /// Whether a source no engine backend can decode is refused at import.
    ///
    /// On by default, because the alternative is an asset that publishes
    /// cleanly and fails on a player. A project transcoding its media by hand
    /// on the way in can turn it off, and then owns the question.
    pub reject_unsupported_profile: bool,
    pub max_width: i64,
    pub max_height: i64,
    pub max_duration_seconds: f64,
}

impl VideoImportSettings {
    /// The ceilings this source is judged against.
    ///
    /// Three of the ten limits are authored; the rest keep their defaults,
    /// because a project has a reason to raise a picture size and no reason to
    /// want more than sixteen streams or a megabyte of tags. Raising a
    /// dimension is also what brings [`VideoLimit::Pixels`] to life: it is
    /// redundant at the defaults and is the only thing standing between a
    /// raised `max_width` and a decoder allocating for 30000x1200.
    ///
    /// [`VideoLimit::Pixels`]: crate::video_limits::VideoLimit::Pixels
    pub fn limits(&self) -> VideoLimits {
        VideoLimits {
            max_width: u32::try_from(self.max_width).unwrap_or(u32::MAX),
            max_height: u32::try_from(self.max_height).unwrap_or(u32::MAX),
            max_duration: self.max_duration_seconds,
            ..VideoLimits::default()
        }
    }
}

impl Default for VideoImportSettings {
    fn default() -> Self {
        let limits = VideoLimits::default();
        Self {
            validation: VideoValidation::Full,
            reject_unsupported_profile: true,
            max_width: i64::from(limits.max_width),
            max_height: i64::from(limits.max_height),
            max_duration_seconds: limits.max_duration,
        }
    }
}

/// The schema the editor renders and the registry validates against.
///
/// The defaults are read off [`VideoLimits::default`] rather than written out
/// again, so the ceiling a project sees in the inspector is the one that
/// applies when it says nothing.
pub fn video_import_settings_schema() -> ImporterSettingsSchema {
    let limits = VideoLimits::default();
    ImporterSettingsSchema::new([
        (
            "validation",
            ImporterSettingField::new(
                ImporterSettingType::Choice {
                    values: ["full", "header"].into_iter().map(str::to_string).collect(),
                },
                ImporterSettingValue::String("full".to_string()),
            )
            .expect("video validation setting must be valid"),
        ),
        (
            "reject_unsupported_profile",
            ImporterSettingField::new(
                ImporterSettingType::Boolean,
                ImporterSettingValue::Boolean(true),
            )
            .expect("video profile-refusal setting must be valid"),
        ),
        (
            "max_width",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(1),
                    maximum: Some(i64::from(u32::MAX)),
                },
                ImporterSettingValue::Integer(i64::from(limits.max_width)),
            )
            .expect("video max-width setting must be valid"),
        ),
        (
            "max_height",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(1),
                    maximum: Some(i64::from(u32::MAX)),
                },
                ImporterSettingValue::Integer(i64::from(limits.max_height)),
            )
            .expect("video max-height setting must be valid"),
        ),
        (
            "max_duration_seconds",
            ImporterSettingField::new(
                ImporterSettingType::Float {
                    minimum: Some(0.0),
                    maximum: None,
                },
                ImporterSettingValue::Float(limits.max_duration),
            )
            .expect("video max-duration setting must be valid"),
        ),
    ])
    .expect("video importer settings schema must be valid")
}

/// Validate a project's settings and read them into the typed shape.
pub fn decode_video_settings(
    settings: &ImporterSettings,
) -> Result<VideoImportSettings, AssetRegistryError> {
    video_import_settings_schema()
        .validate(settings)
        .map_err(|error| {
            AssetRegistryError::Import(format!("invalid video importer settings: {error}"))
        })?;
    acacia_binary::from_value(settings.clone().into()).map_err(|error| {
        AssetRegistryError::Import(format!("invalid video importer settings: {error}"))
    })
}

#[cfg(test)]
#[path = "tests/video_import_settings/mod.rs"]
mod tests;
