//! What a project may say about how its video is imported.
//!
//! The importer either preserves the source container or re-encodes it into
//! the one profile the engine plays. These settings keep the two kinds of
//! ceiling separate: source ceilings refuse media before a decoder opens,
//! while output ceilings tell the transcoder how large an artifact may be.
//!
//! Track selection is deliberately absent. Multi-track selection is deferred
//! from the v1 contract, the engine plays one soundtrack, and there is no
//! multi-track fixture against which to test a choice. FFmpeg's `best(Audio)`
//! remains the answer until that contract and fixture exist.
//!
//! Poster-frame time is deliberately absent too. [`acacia_video::VideoClip`]
//! carries no poster artifact, and editor thumbnails decode a poster from the
//! source instead of anything this importer writes. A setting whose value
//! changes nothing is worse than one that does not exist.

use std::time::Instant;

use acacia_asset::{
    AssetRegistryError, ImporterSettingField, ImporterSettingType, ImporterSettingValue,
    ImporterSettings, ImporterSettingsSchema,
};
use acacia_video_ffmpeg::TranscodeOptions;
use serde::Deserialize;

use crate::video_limits::VideoLimits;

const DEFAULT_MAX_IMPORT_SECONDS: f64 = 1200.0;

/// The first persisted video-import settings contract.
///
/// No v0 settings shipped, so there is no older shape to migrate.
pub const VIDEO_IMPORT_SETTINGS_V1: i64 = 1;

/// Whether an import preserves source bytes or writes the engine's profile.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VideoImportMode {
    /// Preserve media already in the engine's profile and inside the output
    /// ceilings; transcode everything else. This is the default because the
    /// engine ships one decoder, so author media must become what it reads.
    #[default]
    Auto,
    /// Copy the source container without re-encoding it.
    Preserve,
    /// Re-encode the source even when it already matches the engine's profile.
    Transcode,
}

/// How much separate validation a preserved source receives.
///
/// A transcode always decodes the selected tracks in full, whichever value is
/// authored here.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VideoValidation {
    /// Decode every packet before copying. What the importer has always done,
    /// and the only setting that catches a preserved container whose headers
    /// are fine and whose payload is damaged.
    #[default]
    Full,
    /// Read the headers and stop before copying. The limits and the profile
    /// refusal both answer from the headers alone, so this keeps every refusal
    /// below and skips only the full decode -- which on a long clip is the
    /// whole cost of a preserved import.
    Header,
}

/// A project's answers, already validated against [`video_import_settings_schema`].
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VideoImportSettings {
    /// Numeric contract carried in the persisted settings map.
    pub settings_version: i64,
    /// Whether to preserve, always transcode, or automatically publish the
    /// one profile the engine decodes. `auto` is the default so arbitrary
    /// author media does not reach a player the engine cannot read.
    pub mode: VideoImportMode,
    pub validation: VideoValidation,
    /// The wall-clock budget for validation or transcoding, in seconds.
    ///
    /// Zero disables the budget; it does not make every import expire
    /// immediately.
    pub max_import_seconds: f64,
    /// Whether a preserved source no engine backend can decode is refused.
    ///
    /// This governs `preserve`, and `auto` only when it chooses to preserve.
    /// It does not govern `transcode`, because that path writes the profile the
    /// engine plays rather than publishing the source profile.
    pub reject_unsupported_profile: bool,
    /// Whether a transcode retains the source soundtrack.
    ///
    /// This has no effect when the source is preserved.
    pub keep_audio: bool,
    /// The largest source width accepted before import is refused.
    ///
    /// This is a source refusal ceiling, unlike `max_output_width`, which
    /// downscales the published artifact instead of accepting a larger source.
    pub max_width: i64,
    /// The largest source height accepted before import is refused.
    ///
    /// This is a source refusal ceiling, unlike `max_output_height`, which
    /// downscales the published artifact instead of accepting a larger source.
    pub max_height: i64,
    /// The longest source accepted before import is refused.
    pub max_duration_seconds: f64,
    /// The largest width a transcoded artifact may have.
    ///
    /// This downscales output and does not replace `max_width`, which refuses
    /// a source that is too large. The smallest writable 4:2:0 width is two;
    /// this has no effect on preserved bytes.
    pub max_output_width: i64,
    /// The largest height a transcoded artifact may have.
    ///
    /// This downscales output and does not replace `max_height`, which refuses
    /// a source that is too large. The smallest writable 4:2:0 height is two;
    /// this has no effect on preserved bytes.
    pub max_output_height: i64,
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

    /// The artifact choices passed to the canonical-profile transcoder.
    pub(crate) fn transcode_options<'progress>(
        &self,
        deadline: Option<Instant>,
    ) -> TranscodeOptions<'progress> {
        TranscodeOptions {
            max_width: u32::try_from(self.max_output_width)
                .expect("video output width is schema-validated"),
            max_height: u32::try_from(self.max_output_height)
                .expect("video output height is schema-validated"),
            keep_audio: self.keep_audio,
            deadline,
            interrupt: None,
            frame_progress: None,
        }
    }
}

impl Default for VideoImportSettings {
    fn default() -> Self {
        let limits = VideoLimits::default();
        Self {
            settings_version: VIDEO_IMPORT_SETTINGS_V1,
            mode: VideoImportMode::Auto,
            validation: VideoValidation::Full,
            max_import_seconds: DEFAULT_MAX_IMPORT_SECONDS,
            reject_unsupported_profile: true,
            keep_audio: true,
            max_width: i64::from(limits.max_width),
            max_height: i64::from(limits.max_height),
            max_duration_seconds: limits.max_duration,
            max_output_width: i64::from(u32::MAX),
            max_output_height: i64::from(u32::MAX),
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
    ImporterSettingsSchema::new_versioned_v1([
        (
            "mode",
            ImporterSettingField::new(
                ImporterSettingType::Choice {
                    values: ["auto", "preserve", "transcode"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                },
                ImporterSettingValue::String("auto".to_string()),
            )
            .expect("video import-mode setting must be valid"),
        ),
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
            "max_import_seconds",
            ImporterSettingField::new(
                ImporterSettingType::Float {
                    minimum: Some(0.0),
                    maximum: None,
                },
                // Zero means no deadline; the default stays inside the worker
                // request timeout so the importer can report its own failure.
                ImporterSettingValue::Float(DEFAULT_MAX_IMPORT_SECONDS),
            )
            .expect("video max-import-time setting must be valid"),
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
            "keep_audio",
            ImporterSettingField::new(
                ImporterSettingType::Boolean,
                ImporterSettingValue::Boolean(true),
            )
            .expect("video keep-audio setting must be valid"),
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
        (
            "max_output_width",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(2),
                    maximum: Some(i64::from(u32::MAX)),
                },
                ImporterSettingValue::Integer(i64::from(u32::MAX)),
            )
            .expect("video max-output-width setting must be valid"),
        ),
        (
            "max_output_height",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(2),
                    maximum: Some(i64::from(u32::MAX)),
                },
                ImporterSettingValue::Integer(i64::from(u32::MAX)),
            )
            .expect("video max-output-height setting must be valid"),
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
