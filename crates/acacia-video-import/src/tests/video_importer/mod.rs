use super::*;
use acacia_core::AssetId;
use acacia_video::{VideoAudioCodec, VideoCodec, VideoContainer};

use crate::video_import_settings::{VideoImportMode, VideoImportSettings};

mod author_media;
mod cancellation;
mod progress;
mod runtime_profile;

const WEBM: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/stereo_audio.webm");

/// AV1 pictures with an AAC soundtrack. Importable media rather than playable
/// media: FFmpeg decodes all of it, and no engine backend decodes the audio.
const MP4_AAC: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4");

fn damaged_mp4_payload() -> Vec<u8> {
    let mut damaged = MP4_AAC.to_vec();
    let mdat = damaged
        .windows(4)
        .position(|window| window == b"mdat")
        .expect("fixture has a media-data atom");
    let moov = damaged
        .windows(4)
        .position(|window| window == b"moov")
        .expect("fixture has a movie atom");
    damaged[mdat + 4..moov - 4].fill(0);
    damaged
}

/// What a project that has authored nothing gets. The importer validates its
/// settings, so an empty set is not the same thing as an unauthored one --
/// every field has to be present for the schema to accept it, which is the
/// asset registry's job before `execute` ever runs.
fn unauthored() -> acacia_asset::ImporterSettings {
    video_import_settings_schema().defaults()
}

/// The defaults with the typed shape edited, back through the schema. Written
/// this way round so a test states the setting it is about rather than all the
/// others it is not.
fn authored(settings: &VideoImportSettings) -> acacia_asset::ImporterSettings {
    acacia_asset::ImporterSettings::new([
        (
            "settings_version",
            acacia_asset::ImporterSettingValue::Integer(settings.settings_version),
        ),
        (
            "mode",
            acacia_asset::ImporterSettingValue::String(
                match settings.mode {
                    VideoImportMode::Auto => "auto",
                    VideoImportMode::Preserve => "preserve",
                    VideoImportMode::Transcode => "transcode",
                }
                .to_string(),
            ),
        ),
        (
            "validation",
            acacia_asset::ImporterSettingValue::String(
                match settings.validation {
                    VideoValidation::Full => "full",
                    VideoValidation::Header => "header",
                }
                .to_string(),
            ),
        ),
        (
            "max_import_seconds",
            acacia_asset::ImporterSettingValue::Float(settings.max_import_seconds),
        ),
        (
            "reject_unsupported_profile",
            acacia_asset::ImporterSettingValue::Boolean(settings.reject_unsupported_profile),
        ),
        (
            "keep_audio",
            acacia_asset::ImporterSettingValue::Boolean(settings.keep_audio),
        ),
        (
            "max_width",
            acacia_asset::ImporterSettingValue::Integer(settings.max_width),
        ),
        (
            "max_height",
            acacia_asset::ImporterSettingValue::Integer(settings.max_height),
        ),
        (
            "max_duration_seconds",
            acacia_asset::ImporterSettingValue::Float(settings.max_duration_seconds),
        ),
        (
            "max_output_width",
            acacia_asset::ImporterSettingValue::Integer(settings.max_output_width),
        ),
        (
            "max_output_height",
            acacia_asset::ImporterSettingValue::Integer(settings.max_output_height),
        ),
    ])
    .expect("authored settings build")
}

fn make_temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-video-import-{tag}-{}", AssetId::new()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn artifact_paths(
    ctx: &acacia_asset::ImportExecuteRequest,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let output = std::path::PathBuf::from(ctx.output_path(ctx.asset_id()));
    let temporary = temporary_output_path(&output, ctx.asset_id());
    (output, temporary)
}

fn inspect_output(result: &ImportResult) -> SourceInspection {
    let artifact = fs::read(&result.outputs[0].output_path).expect("read published video");
    let media = match acacia_video::parse_canonical_video_artifact(&artifact) {
        Some(result) => result.expect("canonical artifact v1 parses"),
        None => &artifact,
    };
    acacia_video_ffmpeg::inspect(media).expect("published video reads")
}

#[test]
fn metadata_claims_compressed_video_containers() {
    assert_eq!(
        VideoImporter.metadata().algorithm_version,
        "v1-profile-1-settings-1-artifact-1"
    );
    assert_eq!(
        VideoImporter.metadata().extensions,
        acacia_video::IMPORTABLE_VIDEO_EXTENSIONS
    );
}

#[test]
fn default_mode_preserves_a_canonical_container_byte_for_byte() {
    let source_dir = make_temp_dir("source");
    let cache_dir = make_temp_dir("cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        unauthored(),
    );
    let (output, temporary) = artifact_paths(&ctx);
    fs::write(&temporary, b"left by a killed worker").expect("seed stale temporary output");
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("import succeeds");
    assert_eq!(result.outputs[0].type_name, "acacia.video.videoclip");
    assert_eq!(Path::new(&result.outputs[0].output_path), output.as_path());
    assert!(output.exists(), "the finished artifact was published");
    assert!(!temporary.exists(), "the temporary sibling was removed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached video");
    assert_eq!(cached, WEBM);
    let clip = acacia_video::VideoClip::from_bytes(&cached).expect("cached video loads");
    assert_eq!(clip.codec, VideoCodec::Av1);
    assert_eq!(clip.container, VideoContainer::WebM);

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Auto is the default because an author's importable media is not
/// necessarily playable media. The published file itself, rather than the
/// transcoder's report, proves that AAC was replaced with the engine's audio
/// profile alongside its AV1 pictures.
#[test]
fn default_mode_transcodes_unplayable_media_into_the_engine_profile() {
    let source_dir = make_temp_dir("default-transcode-source");
    let cache_dir = make_temp_dir("default-transcode-cache");
    let source_file = source_dir.join("clip.mp4");
    fs::write(&source_file, MP4_AAC).expect("write source");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        unauthored(),
    );
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("auto transcodes the source instead of refusing it");
    let inspection = inspect_output(&result);

    assert_eq!(inspection.codec, VideoCodec::Av1);
    assert_eq!(inspection.container, VideoContainer::WebM);
    assert!(inspection.codec.is_playable());
    let audio = inspection.audio.expect("the soundtrack is retained");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert!(audio.codec.is_playable());

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn a_zero_import_budget_allows_a_forced_transcode() {
    let source_dir = make_temp_dir("forced-transcode-source");
    let cache_dir = make_temp_dir("forced-transcode-cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Transcode,
        max_import_seconds: 0.0,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let (_, temporary) = artifact_paths(&ctx);
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("forced transcode succeeds");
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached video");
    assert_ne!(cached, WEBM, "forced transcode did not copy source bytes");
    assert_eq!(&cached[..4], acacia_video::CANONICAL_VIDEO_ARTIFACT_MAGIC);
    assert_eq!(
        u32::from_le_bytes(cached[4..8].try_into().unwrap()),
        acacia_video_ffmpeg::PROFILE_VERSION
    );
    assert!(
        acacia_video::parse_canonical_video_artifact(&cached)
            .expect("a forced transcode carries the canonical artifact marker")
            .expect("the importer writes canonical artifact v1")
            .starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        "the versioned envelope contains WebM media"
    );
    let clip = acacia_video::VideoClip::from_bytes(&cached).expect("versioned artifact loads");
    assert_eq!(clip.codec, VideoCodec::Av1);

    let inspection = inspect_output(&result);
    assert_eq!(inspection.codec, VideoCodec::Av1);
    assert_eq!(inspection.container, VideoContainer::WebM);
    assert_eq!(
        inspection.audio.expect("the soundtrack remains").codec,
        VideoAudioCodec::Opus
    );
    assert!(!temporary.exists(), "the temporary sibling was removed");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn an_expired_import_budget_names_its_value_source_and_stage() {
    let source_dir = make_temp_dir("budget-source");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");
    let budget_seconds = 0.000_000_001;

    for (tag, mode, stage) in [
        ("validation", VideoImportMode::Preserve, "probing"),
        ("transcode", VideoImportMode::Transcode, "probing"),
    ] {
        let cache_dir = make_temp_dir(tag);
        let settings = authored(&VideoImportSettings {
            mode,
            max_import_seconds: budget_seconds,
            ..VideoImportSettings::default()
        });
        let ctx = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            settings,
        );
        let (output, temporary) = artifact_paths(&ctx);
        let error = VideoImporter
            .execute(&ctx, &mut ())
            .expect_err("the import budget already expired")
            .to_string();

        assert!(
            error.contains(&format!("{budget_seconds} second budget"))
                && error.contains(stage)
                && error.contains(source_file.to_string_lossy().as_ref()),
            "the budget failure names what expired: {error}"
        );
        assert!(!output.exists(), "no finished artifact was published");
        assert!(!temporary.exists(), "the partial artifact was removed");
        fs::remove_dir_all(&cache_dir).ok();
    }

    fs::remove_dir_all(&source_dir).ok();
}

#[test]
fn a_transcode_failure_after_opening_output_publishes_nothing() {
    let source_dir = make_temp_dir("damaged-source");
    let cache_dir = make_temp_dir("damaged-cache");
    let source_file = source_dir.join("clip.mp4");
    fs::write(&source_file, damaged_mp4_payload()).expect("write damaged source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Transcode,
        max_import_seconds: 0.0,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let (output, temporary) = artifact_paths(&ctx);
    let error = VideoImporter
        .execute(&ctx, &mut ())
        .expect_err("damaged packets cannot transcode")
        .to_string();

    assert!(
        error.contains("stream") && (error.contains("audio") || error.contains("video")),
        "the failure names the damaged track: {error}"
    );
    assert!(!output.exists(), "no finished artifact was published");
    assert!(!temporary.exists(), "the partial artifact was removed");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn transcode_mode_does_not_apply_the_source_profile_refusal() {
    let source_dir = make_temp_dir("forced-aac-source");
    let cache_dir = make_temp_dir("forced-aac-cache");
    let source_file = source_dir.join("clip.mp4");
    fs::write(&source_file, MP4_AAC).expect("write source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Transcode,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("the transcoder fixes a profile the engine cannot play");
    assert_eq!(
        inspect_output(&result)
            .audio
            .expect("the soundtrack remains")
            .codec,
        VideoAudioCodec::Opus
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn a_transcode_may_strip_the_soundtrack() {
    let source_dir = make_temp_dir("silent-source");
    let cache_dir = make_temp_dir("silent-cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Transcode,
        keep_audio: false,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("silent transcode succeeds");
    let inspection = inspect_output(&result);
    assert!(inspection.audio.is_none(), "no audio stream was published");
    assert_eq!(inspection.streams, 1);

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn auto_transcodes_a_canonical_source_above_an_output_ceiling() {
    let source_dir = make_temp_dir("downscale-source");
    let cache_dir = make_temp_dir("downscale-cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let settings = authored(&VideoImportSettings {
        max_output_width: 32,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("auto downscales a canonical source above the ceiling");
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached video");
    assert_ne!(cached, WEBM, "a downscale cannot preserve source bytes");

    let inspection = inspect_output(&result);
    assert_eq!((inspection.width, inspection.height), (32, 32));
    assert!(inspection.codec.is_playable());
    assert!(
        inspection
            .audio
            .expect("the soundtrack remains")
            .codec
            .is_playable()
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_rejects_empty_file() {
    let source_dir = make_temp_dir("empty-source");
    let cache_dir = make_temp_dir("empty-cache");
    let source_file = source_dir.join("empty.avi");
    fs::write(&source_file, b"").expect("write source");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        unauthored(),
    );
    let (output, temporary) = artifact_paths(&ctx);
    fs::write(&temporary, b"left by a killed worker").expect("seed stale temporary output");
    assert!(VideoImporter.execute(&ctx, &mut ()).is_err());
    assert!(!output.exists(), "a refusal publishes nothing");
    assert!(
        !temporary.exists(),
        "a refusal removes stale temporary output"
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// A clip whose soundtrack no engine backend decodes is refused at import,
/// rather than importing cleanly and failing on a player. FFmpeg decodes AAC
/// perfectly well, which is exactly why validation alone cannot catch this: the
/// question is what the *engine* can play, and it is asked of the registry's
/// terminal backend, since that is the one every device has.
#[test]
fn import_refuses_a_soundtrack_no_engine_backend_can_play() {
    let source_dir = make_temp_dir("aac-source");
    let cache_dir = make_temp_dir("aac-cache");
    let source_file = source_dir.join("clip.mp4");
    fs::write(&source_file, MP4_AAC).expect("write source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Preserve,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let error = VideoImporter
        .execute(&ctx, &mut ())
        .expect_err("no engine backend decodes aac")
        .to_string();
    assert!(
        error.contains("aac") && error.contains("soundtrack"),
        "the message names what cannot be played and where it is: {error}"
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// The ceilings are the project's rather than the importer's, which is the
/// whole point of the settings: a clip well inside the built-in limits is
/// refused once a project says its media is smaller than that.
#[test]
fn a_lowered_ceiling_refuses_a_clip_the_defaults_accept() {
    let source_dir = make_temp_dir("narrow-source");
    let cache_dir = make_temp_dir("narrow-cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let settings = authored(&VideoImportSettings {
        max_width: 32,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let error = VideoImporter
        .execute(&ctx, &mut ())
        .expect_err("64 is over a ceiling of 32")
        .to_string();
    assert!(
        error.contains("width"),
        "the message names the limit: {error}"
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// A project transcoding its media by hand on the way in can turn the profile
/// refusal off, and then owns the question. The AAC clip is the one the
/// refusal exists for, so it is the one that proves the setting reaches it.
#[test]
fn a_project_may_take_the_profile_question_on_itself() {
    let source_dir = make_temp_dir("permissive-source");
    let cache_dir = make_temp_dir("permissive-cache");
    let source_file = source_dir.join("clip.mp4");
    fs::write(&source_file, MP4_AAC).expect("write source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Preserve,
        reject_unsupported_profile: false,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let result = VideoImporter
        .execute(&ctx, &mut ())
        .expect("the refusal is the only thing that stood in the way");
    assert_eq!(result.outputs[0].type_name, "acacia.video.videoclip");
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached video");
    assert_eq!(cached, MP4_AAC, "preserve copies the source byte for byte");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Header validation skips the decode and nothing else. The file it accepts is
/// one whose pictures cannot all be decoded -- a container with its clusters
/// cut short -- so what is proved is that the expensive pass really was the
/// only thing skipped, rather than that a settings field was read.
///
/// The prefix is searched rather than named, for the reason the same search in
/// `acacia-video-ffmpeg` gives: how much of a container FFmpeg wants before it
/// will state the shape, and where it gives up decoding, are both FFmpeg's
/// business rather than the fixture's.
#[test]
fn unchecked_header_validation_accepts_a_container_the_full_pass_refuses() {
    let source_dir = make_temp_dir("header-source");
    let cache_dir = make_temp_dir("header-cache");
    let source_file = source_dir.join("clip.webm");

    let cut = (1..WEBM.len())
        .step_by(64)
        .find(|end| {
            acacia_video_ffmpeg::inspect(&WEBM[..*end]).is_ok()
                && acacia_video_ffmpeg::validate(&WEBM[..*end]).is_err()
        })
        .expect("some prefix states its shape and will not decode");
    fs::write(&source_file, &WEBM[..cut]).expect("write source");

    for (validation, accepted) in [
        (VideoValidation::Header, true),
        (VideoValidation::Full, false),
    ] {
        let settings = authored(&VideoImportSettings {
            // Only preserved sources run this separate validation pass; a
            // transcode necessarily decodes the complete selected tracks.
            mode: VideoImportMode::Preserve,
            validation,
            reject_unsupported_profile: false,
            ..VideoImportSettings::default()
        });
        let ctx = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            settings,
        );
        assert_eq!(
            VideoImporter.execute(&ctx, &mut ()).is_ok(),
            accepted,
            "{validation:?} should have {} this",
            if accepted { "accepted" } else { "refused" }
        );
    }

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
