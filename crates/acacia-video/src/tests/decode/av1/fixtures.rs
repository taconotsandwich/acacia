use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::super::decoder::Av1Decoder;
use super::sha256;
use super::{drain, open};
use crate::decode::budget::DecodeThreads;
use crate::decode::{FramePayload, Rotation, VideoDecoder, VideoError};
use crate::source::VideoSource;

const VARIABLE_FRAME_RATE: &[u8] =
    include_bytes!("../../../decode/fixtures/variable_frame_rate.webm");
const REORDERED_PRESENTATION: &[u8] =
    include_bytes!("../../../decode/fixtures/reordered_presentation.webm");
const LONG_GOP: &[u8] = include_bytes!("../../../decode/fixtures/long_gop.webm");
const ROTATED: &[u8] = include_bytes!("../../../decode/fixtures/rotated.webm");
const NON_SQUARE_PIXELS: &[u8] = include_bytes!("../../../decode/fixtures/non_square_pixels.webm");
const TRUNCATED: &[u8] = include_bytes!("../../../decode/fixtures/truncated.webm");
const DAMAGED: &[u8] = include_bytes!("../../../decode/fixtures/damaged.webm");
const MANIFEST: &str = include_str!("../../../decode/fixtures/manifest.json");

const MAX_MALFORMED_READS: usize = 128;
const MAX_MALFORMED_BYTES: usize = 1024 * 1024;
const READ_BUDGET_EXHAUSTED: &str = "malformed fixture read budget exhausted";

fn fixture_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/decode/fixtures")
}

#[derive(Clone, Copy)]
struct ManifestEntry {
    file: &'static str,
    sha256: &'static str,
    frame_count: usize,
}

fn manifest_entries() -> Vec<ManifestEntry> {
    let mut entries = Vec::new();
    let mut inside_fixtures = false;
    let mut file = None;
    let mut digest = None;
    let mut frame_count = None;

    for line in MANIFEST.lines() {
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
                file,
                sha256: digest
                    .take()
                    .unwrap_or_else(|| panic!("manifest entry for {file} records its SHA-256")),
                frame_count: frame_count
                    .take()
                    .unwrap_or_else(|| panic!("manifest entry for {file} records its frame count")),
            });
        }
    }
    assert!(!entries.is_empty(), "the manifest has a fixture array");
    entries
}

fn quoted_manifest_value(line: &'static str, prefix: &str) -> Option<&'static str> {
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

    for entry in entries {
        let file = entry.file;
        let expected = entry.sha256;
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

#[test]
fn truncated_media_returns_a_named_error_within_a_bounded_read() {
    assert_named_decode_error(decode_malformed(TRUNCATED, "truncated"), "truncated");
}

#[test]
fn damaged_media_returns_a_named_error_within_a_bounded_read() {
    assert_named_decode_error(decode_malformed(DAMAGED, "damaged"), "damaged");
}

fn decode_malformed(bytes: &'static [u8], name: &str) -> VideoError {
    let source = Arc::new(ReadBudgetSource {
        bytes,
        reads: AtomicUsize::new(0),
        bytes_read: AtomicUsize::new(0),
    });
    let decoder_source: Arc<dyn VideoSource> = source.clone();
    let opened = Av1Decoder::open(decoder_source, false, DecodeThreads::default());
    let error = match opened {
        Err(error) => error,
        Ok(mut decoder) => {
            let mut frames = 0;
            loop {
                match decoder.next_frame() {
                    Err(error) => break error,
                    Ok(Some(_)) if frames < 64 => frames += 1,
                    Ok(Some(_)) => panic!("{name} media produced an unbounded frame sequence"),
                    Ok(None) => panic!("{name} media reached the end without an error"),
                }
            }
        }
    };
    assert!(
        source.reads.load(Ordering::Relaxed) <= MAX_MALFORMED_READS,
        "{name} media exceeded its {MAX_MALFORMED_READS}-read budget"
    );
    assert!(
        source.bytes_read.load(Ordering::Relaxed) <= MAX_MALFORMED_BYTES,
        "{name} media exceeded its {MAX_MALFORMED_BYTES}-byte budget"
    );
    error
}

fn assert_named_decode_error(error: VideoError, name: &str) {
    let VideoError::Decode(message) = error else {
        panic!("{name} media returned {error} instead of a decode error");
    };
    assert!(
        !message.contains(READ_BUDGET_EXHAUSTED),
        "{name} media exhausted the read budget: {message}"
    );
    let stage = message
        .split_once(':')
        .map(|(stage, _)| stage)
        .expect("a decode error names the operation that failed");
    assert!(
        matches!(
            stage,
            "read packet" | "send packet" | "resend packet" | "decode frame"
        ),
        "{name} media failed at unnamed stage `{stage}`: {message}"
    );
}

struct ReadBudgetSource {
    bytes: &'static [u8],
    reads: AtomicUsize,
    bytes_read: AtomicUsize,
}

impl fmt::Debug for ReadBudgetSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReadBudgetSource")
            .field("bytes", &self.bytes.len())
            .field("reads", &self.reads.load(Ordering::Relaxed))
            .field("bytes_read", &self.bytes_read.load(Ordering::Relaxed))
            .finish()
    }
}

impl VideoSource for ReadBudgetSource {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, VideoError> {
        let reads = self.reads.fetch_add(1, Ordering::Relaxed) + 1;
        if reads > MAX_MALFORMED_READS {
            return Err(VideoError::Source(READ_BUDGET_EXHAUSTED.to_owned()));
        }
        let Ok(offset) = usize::try_from(offset) else {
            return Ok(0);
        };
        let Some(available) = self.bytes.get(offset..) else {
            return Ok(0);
        };
        let count = available.len().min(buffer.len());
        let bytes_read = self.bytes_read.fetch_add(count, Ordering::Relaxed) + count;
        if bytes_read > MAX_MALFORMED_BYTES {
            return Err(VideoError::Source(READ_BUDGET_EXHAUSTED.to_owned()));
        }
        buffer[..count].copy_from_slice(&available[..count]);
        Ok(count)
    }
}
