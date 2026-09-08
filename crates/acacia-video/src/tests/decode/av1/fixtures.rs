use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use super::sha256;
use super::{drain, open};
use crate::decode::{FramePayload, Rotation, VideoDecoder};

const VARIABLE_FRAME_RATE: &[u8] =
    include_bytes!("../../../decode/fixtures/variable_frame_rate.webm");
const REORDERED_PRESENTATION: &[u8] =
    include_bytes!("../../../decode/fixtures/reordered_presentation.webm");
const LONG_GOP: &[u8] = include_bytes!("../../../decode/fixtures/long_gop.webm");
const ROTATED: &[u8] = include_bytes!("../../../decode/fixtures/rotated.webm");
const NON_SQUARE_PIXELS: &[u8] = include_bytes!("../../../decode/fixtures/non_square_pixels.webm");
const MANIFEST: &[u8] = include_bytes!("../../../decode/fixtures/manifest.json");

fn fixture_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/decode/fixtures")
}

#[derive(Clone)]
struct ManifestEntry {
    file: String,
    sha256: String,
    reference_file: Option<String>,
    reference_sha256: Option<String>,
    frame_count: usize,
}

fn manifest_entries() -> Vec<ManifestEntry> {
    let manifest = std::str::from_utf8(MANIFEST).expect("fixture manifest is valid UTF-8");
    let mut entries = Vec::new();
    let mut inside_fixtures = false;
    let mut file = None;
    let mut digest = None;
    let mut reference_file = None;
    let mut reference_digest = None;
    let mut frame_count = None;

    for line in manifest.lines() {
        if line == "  \"fixtures\": [" {
            inside_fixtures = true;
            continue;
        }
        if !inside_fixtures {
            continue;
        }
        if line == "  ]," {
            break;
        }
        if let Some(value) = quoted_manifest_value(line, "      \"file\": ") {
            file = Some(value);
        } else if let Some(value) = quoted_manifest_value(line, "      \"sha256\": ") {
            digest = Some(value);
        } else if let Some(value) = quoted_manifest_value(line, "        \"file\": ") {
            reference_file = Some(value);
        } else if let Some(value) = quoted_manifest_value(line, "        \"sha256\": ") {
            reference_digest = Some(value);
        } else if let Some(value) = line.strip_prefix("        \"frame_count\": ") {
            frame_count = Some(
                value
                    .strip_suffix(',')
                    .expect("manifest frame counts have a following field")
                    .parse()
                    .expect("manifest frame counts are non-negative integers"),
            );
        } else if matches!(line, "    }," | "    }") {
            let file = file.take().expect("each fixture entry names its file");
            entries.push(ManifestEntry {
                file: file.to_owned(),
                sha256: digest
                    .take()
                    .unwrap_or_else(|| panic!("manifest entry for {file} records its SHA-256"))
                    .to_owned(),
                reference_file: reference_file.take().map(str::to_owned),
                reference_sha256: reference_digest.take().map(str::to_owned),
                frame_count: frame_count
                    .take()
                    .unwrap_or_else(|| panic!("manifest entry for {file} records its frame count")),
            });
        }
    }
    assert!(!entries.is_empty(), "the manifest has a fixture array");
    entries
}

fn quoted_manifest_value<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let value = line.strip_prefix(prefix)?;
    let value = value.strip_suffix(',').unwrap_or(value);
    value.strip_prefix('"')?.strip_suffix('"')
}

/// Read a fixture's generated frame count from the checked-in manifest.
pub(super) fn manifested_frame_count(file: &str) -> usize {
    manifest_entries()
        .into_iter()
        .find(|entry| entry.file == file)
        .map(|entry| entry.frame_count)
        .unwrap_or_else(|| panic!("manifest has a frame count for {file}"))
}

#[test]
fn every_committed_fixture_matches_the_manifest() {
    let entries = manifest_entries();
    let directory = fixture_directory();
    let mut manifested = BTreeSet::new();
    let mut manifested_references = BTreeSet::new();

    for entry in entries {
        let file = entry.file.as_str();
        let expected = entry.sha256.as_str();
        manifested.insert(file.to_owned());

        let path = directory.join(file);
        let bytes = fs::read(&path).unwrap_or_else(|error| {
            panic!("manifested fixture {} is missing: {error}", path.display())
        });
        let actual = sha256::digest_hex(&bytes);
        assert_eq!(
            actual, expected,
            "fixture {file} changed without its manifest"
        );

        match (
            entry.reference_file.as_deref(),
            entry.reference_sha256.as_deref(),
        ) {
            (Some(reference_file), Some(reference_sha256)) => {
                manifested_references.insert(reference_file.to_owned());
                let path = directory.join(reference_file);
                let bytes = fs::read(&path).unwrap_or_else(|error| {
                    panic!(
                        "manifested reference {} is missing: {error}",
                        path.display()
                    )
                });
                let actual = sha256::digest_hex(&bytes);
                assert_eq!(
                    actual, reference_sha256,
                    "reference {reference_file} changed without its manifest"
                );
            }
            (None, None) => {}
            _ => panic!("fixture {file} has an incomplete reference manifest entry"),
        }
    }

    for entry in fs::read_dir(&directory).expect("the fixture directory exists") {
        let entry = entry.expect("fixture directory entries are readable");
        if !entry.file_type().expect("fixture metadata reads").is_file() {
            continue;
        }
        let file = entry
            .file_name()
            .into_string()
            .expect("fixture names are UTF-8");
        if file == "manifest.json" {
            continue;
        }
        assert!(
            manifested.contains(&file),
            "committed fixture {file} has no manifest entry"
        );
    }

    let reference_directory = directory.join("references");
    for entry in fs::read_dir(&reference_directory).expect("the reference directory exists") {
        let entry = entry.expect("reference directory entries are readable");
        if !entry
            .file_type()
            .expect("reference metadata reads")
            .is_file()
        {
            continue;
        }
        let file = entry
            .file_name()
            .into_string()
            .expect("reference names are UTF-8");
        let relative = format!("references/{file}");
        assert!(
            manifested_references.contains(&relative),
            "committed reference {relative} has no manifest entry"
        );
    }
}

#[test]
fn fixture_hashes_use_standard_sha256() {
    assert_eq!(
        sha256::digest_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256::digest_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn variable_frame_rate_frames_do_not_share_one_duration() {
    let frames = drain(&mut open(VARIABLE_FRAME_RATE));
    assert!(frames.len() > 1, "the fixture needs more than one frame");
    assert!(
        frames
            .windows(2)
            .any(|pair| (pair[0].duration - pair[1].duration).abs() > 1.0e-6),
        "all decoded frame durations were {:#?}",
        frames
            .iter()
            .map(|frame| frame.duration)
            .collect::<Vec<_>>()
    );
}

#[test]
fn reordered_frames_arrive_in_presentation_order() {
    let frames = drain(&mut open(REORDERED_PRESENTATION));
    assert!(frames.len() > 1, "the fixture needs more than one frame");
    for pair in frames.windows(2) {
        assert!(
            pair[1].pts >= pair[0].pts,
            "presentation time went backwards from {} to {}",
            pair[0].pts,
            pair[1].pts
        );
    }
}

#[test]
fn seeking_inside_a_long_gop_returns_the_frame_covering_the_target() {
    const FRAME_INSIDE_SECOND_GOP: usize = 37;

    let expected = drain(&mut open(LONG_GOP))
        .into_iter()
        .nth(FRAME_INSIDE_SECOND_GOP)
        .expect("the fixture carries 90 frames");
    let target = expected.pts + expected.duration / 2.0;

    let mut decoder = open(LONG_GOP);
    decoder.seek(target).expect("seek succeeds");
    let actual = decoder
        .next_frame()
        .expect("the first frame after the seek decodes")
        .expect("the seek lands inside the clip");

    assert!(
        actual.pts <= target && actual.pts + actual.duration > target,
        "frame at {} lasting {} does not cover {target}",
        actual.pts,
        actual.duration
    );
    assert!(
        (actual.pts - expected.pts).abs() < 1.0e-6,
        "seek returned the frame at {} instead of {}",
        actual.pts,
        expected.pts
    );
    let FramePayload::Yuv420Planar(actual_planes) = &actual.payload;
    let FramePayload::Yuv420Planar(expected_planes) = &expected.payload;
    assert_eq!(
        actual_planes.y, expected_planes.y,
        "the timestamp was right but the decoded picture was not"
    );
}

#[test]
fn rotation_and_pixel_aspect_ratio_reach_decoded_frames() {
    let rotated = open(ROTATED)
        .next_frame()
        .expect("rotated frame decodes")
        .expect("the rotated fixture has a frame");
    assert_eq!(rotated.geometry.rotation, Rotation::Cw90);

    let non_square = open(NON_SQUARE_PIXELS)
        .next_frame()
        .expect("non-square frame decodes")
        .expect("the non-square fixture has a frame");
    assert!(
        (non_square.geometry.pixel_aspect_ratio - 2.0).abs() < f32::EPSILON,
        "pixel aspect ratio was {}",
        non_square.geometry.pixel_aspect_ratio
    );
}
