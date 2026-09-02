use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ffmpeg_next as ff;
use serde_json::Value;

use super::TempDirectory;
use crate::author_inspect::{self, AuthorInspection, AuthorVideoInspection};
use crate::capability::{regeneration_summary, report_test_summary};
use crate::generate::GeneratedFixtures;
use crate::manifest::{self, ProfileSet};
use crate::spec::{self, AuthorMediaKind, AuthorMediaSpec};

#[test]
fn regenerated_author_media_have_the_properties_their_manifest_claims() {
    ff::init().expect("initialize FFmpeg for author fixture inspection");
    let directory = TempDirectory::new("author").expect("create author fixture directory");
    let generated = crate::author::generate_all(directory.path(), spec::author_media_specs())
        .expect("generate author media");
    let runtime = GeneratedFixtures {
        fixtures: Vec::new(),
        absent: Vec::new(),
    };
    manifest::write_manifest(
        directory.path(),
        &runtime,
        &generated,
        ProfileSet::CheckedIn,
    )
    .expect("write author-media manifest");

    let manifest = fs::read_to_string(directory.path().join(manifest::MANIFEST_FILE))
        .expect("read regenerated author-media manifest");
    let entries = author_manifest_entries(&manifest);
    assert_eq!(entries.len(), generated.fixtures.len());
    for fixture in &generated.fixtures {
        let inspection = author_inspect::inspect(&fixture.path)
            .unwrap_or_else(|error| panic!("inspect {}: {error}", fixture.spec.file));
        let entry = manifest_entry(&entries, fixture.spec.file);
        assert_eq!(
            assert_author_properties(fixture.spec.kind, &inspection, fixture.spec.file),
            None,
            "{} was regenerated without its declared decoder capability",
            fixture.spec.file
        );
        assert_manifest_claims(entry, &fixture.spec, &inspection, &fixture.arguments);
    }
    let committed_directory = fixture_directory();
    let committed_manifest = fs::read_to_string(committed_directory.join(manifest::MANIFEST_FILE))
        .expect("read checked-in fixture manifest for declined regeneration");
    let committed_entries = author_manifest_entries(&committed_manifest);
    for fixture in &generated.absent {
        assert!(!fixture.missing_capabilities.is_empty());
        let entry = manifest_entry(&committed_entries, fixture.spec.file);
        let _ = assert_checked_in_author_fixture(&committed_directory, entry, &fixture.spec);
    }
    assert_eq!(
        spec::author_media_specs().len(),
        generated.fixtures.len() + generated.absent.len()
    );
    let regenerated = generated
        .fixtures
        .iter()
        .map(|fixture| fixture.spec.file.to_owned())
        .collect::<Vec<_>>();
    let declined = generated
        .absent
        .iter()
        .map(|fixture| format!("{} ({})", fixture.spec.file, fixture.reason))
        .collect::<Vec<_>>();
    report_test_summary(&regeneration_summary(
        "author fixture",
        &regenerated,
        &declined,
    ));
}

#[test]
fn checked_in_author_media_match_the_manifest_and_their_declared_properties() {
    ff::init().expect("initialize FFmpeg for checked-in author fixtures");
    let directory = fixture_directory();
    let manifest = fs::read_to_string(directory.join(manifest::MANIFEST_FILE))
        .expect("read checked-in fixture manifest");
    let entries = author_manifest_entries(&manifest);
    let mut manifested = BTreeSet::new();
    let mut fully_checked = Vec::new();
    let mut missing_decoders = Vec::new();

    for spec in spec::author_media_specs() {
        let Some(entry) = entries.iter().find(|entry| entry.file == spec.file) else {
            let reason = absent_manifest_reason(&manifest, spec.file)
                .unwrap_or_else(|| "the manifest does not account for it".to_owned());
            panic!("author fixture {} was not run: {reason}", spec.file);
        };
        manifested.insert(spec.file.to_owned());
        match assert_checked_in_author_fixture(&directory, entry, &spec) {
            Some(codec) => missing_decoders.push(format!("{} ({codec})", spec.file)),
            None => fully_checked.push(spec.file.to_owned()),
        }
    }

    assert_eq!(entries.len(), manifested.len());
    assert_no_unmanifested_author_files(&directory, &manifested);
    report_inspection_outcomes("checked-in", &fully_checked, &missing_decoders);
}

fn fixture_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures")
}

fn assert_checked_in_author_fixture(
    directory: &Path,
    entry: &AuthorManifestEntry,
    spec: &AuthorMediaSpec,
) -> Option<String> {
    let path = directory.join(spec.file);
    let bytes = fs::read(&path)
        .unwrap_or_else(|error| panic!("read author fixture {}: {error}", path.display()));
    assert_eq!(
        crate::sha256::digest_hex(&bytes),
        entry.sha256,
        "{} changed without its manifest",
        spec.file
    );
    let inspection = author_inspect::inspect(&path)
        .unwrap_or_else(|error| panic!("inspect {}: {error}", spec.file));
    let outcome = assert_author_properties(spec.kind, &inspection, spec.file);
    let arguments = crate::author::recorded_arguments(spec.kind);
    assert_manifest_claims(entry, spec, &inspection, &arguments);
    outcome
}

fn report_inspection_outcomes(label: &str, fully_checked: &[String], missing_decoders: &[String]) {
    let fully_checked = if fully_checked.is_empty() {
        "none".to_owned()
    } else {
        fully_checked.join(", ")
    };
    let missing_decoders = if missing_decoders.is_empty() {
        "none".to_owned()
    } else {
        missing_decoders.join(", ")
    };
    report_test_summary(&format!(
        "{label} author-fixture outcomes -- fully checked: {fully_checked}; header evidence retained because this FFmpeg build has no decoder: {missing_decoders}"
    ));
}

fn assert_no_unmanifested_author_files(directory: &Path, manifested: &BTreeSet<String>) {
    let author_directory = directory.join("author");
    for entry in fs::read_dir(&author_directory).expect("the author fixture directory exists") {
        let entry = entry.expect("author fixture entries are readable");
        if !entry
            .file_type()
            .expect("author fixture metadata reads")
            .is_file()
        {
            continue;
        }
        let relative = format!(
            "author/{}",
            entry
                .file_name()
                .into_string()
                .expect("author fixture names are UTF-8")
        );
        assert!(
            manifested.contains(&relative),
            "committed author fixture {relative} has no manifest entry"
        );
    }
}

fn assert_manifest_claims(
    entry: &AuthorManifestEntry,
    spec: &AuthorMediaSpec,
    inspection: &AuthorInspection,
    arguments: &[String],
) {
    assert_eq!(entry.file, spec.file);
    assert_eq!(entry.purpose, spec.purpose, "{} purpose", spec.file);
    assert_eq!(
        entry.disposition,
        spec.disposition.to_string(),
        "{} disposition",
        spec.file
    );
    assert!(!entry.libavcodec.is_empty(), "{} libavcodec", spec.file);
    assert!(!entry.libavformat.is_empty(), "{} libavformat", spec.file);
    assert!(
        entry.ffmpeg_executable.starts_with("ffmpeg version "),
        "{} executable provenance",
        spec.file
    );
    assert_eq!(
        entry.file_extension,
        Path::new(spec.file)
            .extension()
            .and_then(|extension| extension.to_str())
            .expect("author fixture extension is UTF-8"),
        "{} extension",
        spec.file
    );
    assert_eq!(
        entry.container,
        spec.kind.container(),
        "{} container",
        spec.file
    );
    assert_eq!(
        entry.container, inspection.container,
        "{} measured container",
        spec.file
    );
    assert_eq!(entry.video_codec.as_deref(), spec.kind.video_codec());
    assert_eq!(entry.audio_codec.as_deref(), spec.kind.audio_codec());
    let expected_profile =
        (spec.kind == AuthorMediaKind::TenBitAv1WebM).then_some("Main; 10-bit; 4:2:0");
    assert_eq!(entry.av1_profile.as_deref(), expected_profile);
    assert_eq!(entry.engine_refusal.as_deref(), spec.engine_refusal);
    assert_eq!(
        entry.encoders,
        spec.ffmpeg_requirements
            .encoders
            .iter()
            .map(|encoder| (*encoder).to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(entry.ffmpeg_arguments, arguments);
}

fn assert_author_properties(
    kind: AuthorMediaKind,
    inspection: &AuthorInspection,
    file: &str,
) -> Option<String> {
    assert_eq!(inspection.container, kind.container(), "{file} container");
    assert_eq!(
        inspection.video_codec,
        expected_video_codec(kind),
        "{file} video codec"
    );
    assert_eq!(
        inspection.audio_codec,
        expected_audio_codec(kind),
        "{file} audio codec"
    );

    let (pixel_format, av1_profile, video_frames) = match &inspection.video {
        AuthorVideoInspection::Absent => {
            assert_eq!(
                kind,
                AuthorMediaKind::AudioOnlyWebM,
                "{file} unexpectedly has no video stream"
            );
            return None;
        }
        AuthorVideoInspection::MissingDecoder {
            codec,
            packets,
            av1_profile,
        } => {
            assert_eq!(
                Some(codec),
                expected_video_codec(kind).as_ref(),
                "{file} missing decoder does not match its video codec"
            );
            assert!(*packets > 0, "{file} has no encoded video packets");
            assert_eq!(
                *av1_profile,
                (kind == AuthorMediaKind::TenBitAv1WebM).then_some(0),
                "{file} decoder-free AV1 profile"
            );
            return Some(codec.name().to_owned());
        }
        AuthorVideoInspection::Decoded {
            pixel_format,
            av1_profile,
            frames,
        } => (*pixel_format, *av1_profile, *frames),
    };

    match kind {
        AuthorMediaKind::AnimatedGif => {
            assert!(video_frames > 1, "{file} is not animated");
        }
        AuthorMediaKind::AudioOnlyWebM => panic!("{file} unexpectedly contains video"),
        _ => assert!(video_frames > 0, "{file} contains no pictures"),
    }
    if kind == AuthorMediaKind::TenBitAv1WebM {
        assert_eq!(av1_profile, Some(0), "{file} is not AV1 Main");
        assert_eq!(
            pixel_format,
            Some(ff::format::Pixel::YUV420P10LE),
            "{file} is not the refused 10-bit 4:2:0 profile"
        );
    } else {
        assert_eq!(av1_profile, None, "{file} unexpectedly contains AV1");
    }
    None
}

fn expected_video_codec(kind: AuthorMediaKind) -> Option<ff::codec::Id> {
    match kind {
        AuthorMediaKind::H264AacMp4 => Some(ff::codec::Id::H264),
        AuthorMediaKind::Vp9OpusWebM | AuthorMediaKind::WebMNamedMp4 => Some(ff::codec::Id::VP9),
        AuthorMediaKind::HevcMp4 => Some(ff::codec::Id::HEVC),
        AuthorMediaKind::AnimatedGif => Some(ff::codec::Id::GIF),
        AuthorMediaKind::AudioOnlyWebM => None,
        AuthorMediaKind::TenBitAv1WebM => Some(ff::codec::Id::AV1),
    }
}

fn expected_audio_codec(kind: AuthorMediaKind) -> Option<ff::codec::Id> {
    match kind {
        AuthorMediaKind::H264AacMp4 => Some(ff::codec::Id::AAC),
        AuthorMediaKind::Vp9OpusWebM
        | AuthorMediaKind::AudioOnlyWebM
        | AuthorMediaKind::WebMNamedMp4 => Some(ff::codec::Id::OPUS),
        AuthorMediaKind::HevcMp4
        | AuthorMediaKind::AnimatedGif
        | AuthorMediaKind::TenBitAv1WebM => None,
    }
}

struct AuthorManifestEntry {
    file: String,
    sha256: String,
    purpose: String,
    disposition: String,
    libavcodec: String,
    libavformat: String,
    ffmpeg_executable: String,
    file_extension: String,
    container: String,
    video_codec: Option<String>,
    audio_codec: Option<String>,
    av1_profile: Option<String>,
    engine_refusal: Option<String>,
    encoders: Vec<String>,
    ffmpeg_arguments: Vec<String>,
}

fn author_manifest_entries(manifest: &str) -> Vec<AuthorManifestEntry> {
    let manifest: Value = serde_json::from_str(manifest).expect("parse fixture manifest");
    manifest["author_media"]
        .as_array()
        .expect("author_media manifest section is an array")
        .iter()
        .map(|entry| AuthorManifestEntry {
            file: required_string(&entry["file"], "file"),
            sha256: required_string(&entry["sha256"], "sha256"),
            purpose: required_string(&entry["purpose"], "purpose"),
            disposition: required_string(&entry["disposition"], "disposition"),
            libavcodec: required_string(&entry["libraries"]["libavcodec"], "libavcodec"),
            libavformat: required_string(&entry["libraries"]["libavformat"], "libavformat"),
            ffmpeg_executable: required_string(
                &entry["libraries"]["ffmpeg_executable"],
                "ffmpeg_executable",
            ),
            file_extension: required_string(
                &entry["parameters"]["file_extension"],
                "file_extension",
            ),
            container: required_string(&entry["parameters"]["container"], "container"),
            video_codec: optional_string(&entry["parameters"]["video_codec"], "video_codec"),
            audio_codec: optional_string(&entry["parameters"]["audio_codec"], "audio_codec"),
            av1_profile: optional_string(&entry["parameters"]["av1_profile"], "av1_profile"),
            engine_refusal: optional_string(
                &entry["parameters"]["engine_refusal"],
                "engine_refusal",
            ),
            encoders: required_string_array(&entry["parameters"]["encoders"], "encoders"),
            ffmpeg_arguments: required_string_array(
                &entry["parameters"]["ffmpeg_arguments"],
                "ffmpeg_arguments",
            ),
        })
        .collect()
}

fn manifest_entry<'a>(entries: &'a [AuthorManifestEntry], file: &str) -> &'a AuthorManifestEntry {
    entries
        .iter()
        .find(|entry| entry.file == file)
        .unwrap_or_else(|| panic!("manifest has no author entry for {file}"))
}

fn required_string(value: &Value, name: &str) -> String {
    optional_string(value, name).unwrap_or_else(|| panic!("author manifest {name} is null"))
}

fn optional_string(value: &Value, name: &str) -> Option<String> {
    if value.is_null() {
        return None;
    }
    Some(
        value
            .as_str()
            .unwrap_or_else(|| panic!("author manifest {name} is not a string"))
            .to_owned(),
    )
}

fn required_string_array(value: &Value, name: &str) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("author manifest {name} is not an array"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("author manifest {name} contains a non-string"))
                .to_owned()
        })
        .collect()
}

fn absent_manifest_reason(manifest: &str, wanted: &str) -> Option<String> {
    let manifest: Value = serde_json::from_str(manifest).expect("parse fixture manifest");
    manifest["absent_fixtures"]
        .as_array()
        .expect("absent_fixtures manifest section is an array")
        .iter()
        .find(|entry| entry["file"].as_str() == Some(wanted))
        .and_then(|entry| entry["reason"].as_str())
        .map(str::to_owned)
}
