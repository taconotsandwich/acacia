use super::*;

use acacia_video::{VideoAudioCodec, VideoAudioMetadata, VideoCodec, VideoContainer};
use acacia_video_ffmpeg::SourceInspection;

use crate::video_limits::{VideoLimit, VideoLimits};

/// The schema's defaults with one key replaced, which is how a project authors
/// a single setting.
fn settings_with(key: &str, value: ImporterSettingValue) -> ImporterSettings {
    settings_with_many(&[(key, value)])
}

fn settings_with_many(values_to_replace: &[(&str, ImporterSettingValue)]) -> ImporterSettings {
    let mut values: Vec<(String, ImporterSettingValue)> = video_import_settings_schema()
        .defaults()
        .values()
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    for replacement in values_to_replace {
        let key = replacement.0;
        let value = &replacement.1;
        match values.iter_mut().find(|(name, _)| name == key) {
            Some(entry) => entry.1 = value.clone(),
            None => values.push((key.to_string(), value.clone())),
        }
    }
    ImporterSettings::new(values).expect("settings build")
}

/// The schema's own defaults are what a project gets when it says nothing, so
/// they have to decode into the same values the typed default carries. Two
/// declarations of one fact, worth keeping only while they agree.
#[test]
fn the_schema_defaults_are_the_typed_defaults() {
    let decoded = decode_video_settings(&video_import_settings_schema().defaults())
        .expect("the schema's own defaults validate");
    assert_eq!(decoded, VideoImportSettings::default());
}

#[test]
fn reencoding_settings_round_trip_through_the_schema() {
    let settings = settings_with_many(&[
        (
            "mode",
            ImporterSettingValue::String("transcode".to_string()),
        ),
        ("max_import_seconds", ImporterSettingValue::Float(300.0)),
        ("keep_audio", ImporterSettingValue::Boolean(false)),
        ("max_output_width", ImporterSettingValue::Integer(1280)),
        ("max_output_height", ImporterSettingValue::Integer(720)),
    ]);
    let decoded = decode_video_settings(&settings).expect("authored settings validate and decode");

    assert_eq!(
        decoded,
        VideoImportSettings {
            mode: VideoImportMode::Transcode,
            max_import_seconds: 300.0,
            keep_audio: false,
            max_output_width: 1280,
            max_output_height: 720,
            ..VideoImportSettings::default()
        }
    );
}

#[test]
fn a_negative_import_budget_is_refused_by_name() {
    let settings = settings_with("max_import_seconds", ImporterSettingValue::Float(-0.001));
    let error = decode_video_settings(&settings)
        .expect_err("an import budget cannot be negative")
        .to_string();

    assert!(
        error.contains("max_import_seconds"),
        "the message names the budget: {error}"
    );
}

#[test]
fn output_ceilings_refuse_a_dimension_the_profile_cannot_write() {
    for key in ["max_output_width", "max_output_height"] {
        let settings = settings_with(key, ImporterSettingValue::Integer(1));
        let error = decode_video_settings(&settings)
            .expect_err("4:2:0 output dimensions cannot be one pixel")
            .to_string();
        assert!(
            error.contains(key),
            "the message names the ceiling: {error}"
        );
    }
}

/// And those defaults are the built-in ceilings, so giving the importer
/// settings changed no import that does not author them.
#[test]
fn the_defaults_are_the_limits_the_importer_already_had() {
    assert_eq!(
        VideoImportSettings::default().limits(),
        VideoLimits::default()
    );
}

#[test]
fn a_project_can_lower_a_ceiling() {
    let settings = VideoImportSettings {
        max_width: 1280,
        max_height: 720,
        ..VideoImportSettings::default()
    };

    let limits = settings.limits();
    assert_eq!(limits.max_width, 1280);
    assert_eq!(limits.max_height, 720);
    assert_eq!(
        limits.max_streams,
        VideoLimits::default().max_streams,
        "an unauthored limit keeps its default"
    );
}

/// Raising a dimension is what brings the area limit to life: it is redundant
/// at the defaults, and is the only thing left between a raised `max_width` and
/// a decoder allocating for a picture nothing should hold.
#[test]
fn raising_a_dimension_leaves_the_area_limit_standing() {
    let settings = VideoImportSettings {
        max_width: 32_768,
        ..VideoImportSettings::default()
    };

    let inspection = SourceInspection {
        codec: VideoCodec::Av1,
        container: VideoContainer::WebM,
        width: 30_000,
        height: 1200,
        frame_rate: 30.0,
        frame_count: Some(300),
        duration: 10.0,
        audio: Some(VideoAudioMetadata {
            codec: VideoAudioCodec::Opus,
            sample_rate: 48_000,
            channels: 2,
        }),
        streams: 2,
        metadata_bytes: 64,
    };

    let error = settings
        .limits()
        .check(&inspection)
        .expect_err("36 megapixels is over the area limit");
    assert_eq!(error.limit, VideoLimit::Pixels);
}

#[test]
fn a_value_outside_the_schema_is_refused_by_name() {
    let settings = settings_with(
        "validation",
        ImporterSettingValue::String("some".to_string()),
    );
    let error = decode_video_settings(&settings)
        .expect_err("there are two validation strictnesses")
        .to_string();
    assert!(
        error.contains("validation"),
        "the message names the setting: {error}"
    );
}

#[test]
fn an_unknown_setting_is_refused_rather_than_ignored() {
    let settings = settings_with("poster_frame_time", ImporterSettingValue::Float(1.0));
    assert!(
        decode_video_settings(&settings).is_err(),
        "a setting the importer does not have is a project asking for something it will not get"
    );
}

#[test]
fn the_persisted_settings_carry_numeric_v1() {
    let defaults = video_import_settings_schema().defaults();
    assert_eq!(
        defaults.get("settings_version"),
        Some(&ImporterSettingValue::Integer(VIDEO_IMPORT_SETTINGS_V1))
    );
    assert_eq!(
        decode_video_settings(&defaults)
            .expect("v1 defaults decode")
            .settings_version,
        VIDEO_IMPORT_SETTINGS_V1
    );
}

#[test]
fn newer_and_pre_v1_settings_name_both_versions() {
    for (version, expected_text) in [
        (0, "version 0 is unsupported; expected version 1"),
        (2, "version 2 is newer than supported version 1"),
    ] {
        let settings = settings_with("settings_version", ImporterSettingValue::Integer(version));
        let error = decode_video_settings(&settings)
            .expect_err("video import settings only support v1")
            .to_string();
        assert!(error.contains(expected_text), "{error}");
    }
}
