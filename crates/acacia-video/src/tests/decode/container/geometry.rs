use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{MAX_HEADER_BYTES, parse, read};
use crate::decode::{DecodeInterrupt, InterruptFlag, Rotation, VideoError};
use crate::source::VideoSource;

const SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];
const TRACKS: &[u8] = &[0x16, 0x54, 0xae, 0x6b];
const TRACK_ENTRY: &[u8] = &[0xae];
const TRACK_TYPE: &[u8] = &[0x83];
const VIDEO: &[u8] = &[0xe0];
const PIXEL_WIDTH: &[u8] = &[0xb0];
const PIXEL_HEIGHT: &[u8] = &[0xba];
const DISPLAY_WIDTH: &[u8] = &[0x54, 0xb0];
const DISPLAY_HEIGHT: &[u8] = &[0x54, 0xba];
const PROJECTION: &[u8] = &[0x76, 0x70];
const PROJECTION_TYPE: &[u8] = &[0x76, 0x71];
const PROJECTION_POSE_ROLL: &[u8] = &[0x76, 0x75];

#[test]
fn display_dimensions_report_two_to_one_pixels() {
    let bytes = matroska(&[
        uint(PIXEL_WIDTH, 64),
        uint(PIXEL_HEIGHT, 64),
        uint(DISPLAY_WIDTH, 128),
        uint(DISPLAY_HEIGHT, 64),
    ]);

    let geometry = parse(&bytes, bytes.len()).expect("the test header has a video track");

    assert_eq!(geometry.pixel_aspect_ratio, 2.0);
    assert_eq!(geometry.rotation, Rotation::None);
}

#[test]
fn negative_ninety_degree_pose_roll_reports_clockwise_rotation() {
    let projection = element(
        PROJECTION,
        &[
            uint(PROJECTION_TYPE, 0),
            element(PROJECTION_POSE_ROLL, &(-90.0f32).to_be_bytes()),
        ]
        .concat(),
    );
    let bytes = matroska(&[uint(PIXEL_WIDTH, 64), uint(PIXEL_HEIGHT, 64), projection]);

    let geometry = parse(&bytes, bytes.len()).expect("the test header has a video track");

    assert_eq!(geometry.rotation, Rotation::Cw90);
}

#[test]
fn missing_display_metadata_is_identity() {
    let bytes = matroska(&[uint(PIXEL_WIDTH, 64), uint(PIXEL_HEIGHT, 64)]);

    let geometry = parse(&bytes, bytes.len()).expect("the test header has a video track");

    assert!(geometry.is_identity());
}

#[test]
fn malformed_geometry_is_identity() {
    let bytes = matroska(&[uint(PIXEL_WIDTH, 64), uint(PIXEL_HEIGHT, 64), uint(DISPLAY_WIDTH, 128)]);

    let geometry = parse(&bytes, bytes.len()).expect("the video track falls back to identity");

    assert!(geometry.is_identity());
}

#[test]
fn non_rectangular_projection_does_not_rotate_the_picture() {
    let projection = element(
        PROJECTION,
        &[
            uint(PROJECTION_TYPE, 1),
            element(PROJECTION_POSE_ROLL, &(-90.0f32).to_be_bytes()),
        ]
        .concat(),
    );
    let bytes = matroska(&[uint(PIXEL_WIDTH, 64), uint(PIXEL_HEIGHT, 64), projection]);

    let geometry = parse(&bytes, bytes.len()).expect("the test header has a video track");

    assert_eq!(geometry.rotation, Rotation::None);
}

#[test]
fn header_reads_are_capped() {
    let source = RecordingSource::new((MAX_HEADER_BYTES as u64) * 2);

    let geometry = read(&source, &InterruptFlag::default());

    assert!(geometry.is_identity());
    assert_eq!(source.requested.load(Ordering::Relaxed), MAX_HEADER_BYTES);
}

#[test]
fn a_preinterrupted_geometry_read_does_not_touch_the_source() {
    let source = RecordingSource::new(MAX_HEADER_BYTES as u64);
    let interrupt = InterruptFlag::default();
    interrupt.interrupt();

    let geometry = read(&source, &interrupt);

    assert!(geometry.is_identity());
    assert_eq!(source.requested.load(Ordering::Relaxed), 0);
}

fn matroska(video_fields: &[Vec<u8>]) -> Vec<u8> {
    let video = element(VIDEO, &video_fields.concat());
    let entry = element(TRACK_ENTRY, &[uint(TRACK_TYPE, 1), video].concat());
    let tracks = element(TRACKS, &entry);
    element(SEGMENT, &tracks)
}

fn uint(id: &[u8], value: u64) -> Vec<u8> {
    let encoded = value.to_be_bytes();
    let first = encoded.iter().position(|byte| *byte != 0).unwrap_or(encoded.len() - 1);
    element(id, &encoded[first..])
}

fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
    let size = u8::try_from(content.len()).expect("test elements fit a one-byte EBML size");
    assert!(size < 127, "test elements use a known one-byte EBML size");
    let mut bytes = Vec::with_capacity(id.len() + 1 + content.len());
    bytes.extend_from_slice(id);
    bytes.push(0x80 | size);
    bytes.extend_from_slice(content);
    bytes
}

struct RecordingSource {
    size: u64,
    requested: AtomicUsize,
}

impl RecordingSource {
    fn new(size: u64) -> Self {
        Self {
            size,
            requested: AtomicUsize::new(0),
        }
    }
}

impl fmt::Debug for RecordingSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RecordingSource").finish()
    }
}

impl VideoSource for RecordingSource {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, VideoError> {
        assert_eq!(offset, 0);
        self.requested.store(buffer.len(), Ordering::Relaxed);
        Ok(0)
    }
}

#[test]
fn zero_pixel_width_rejects_geometry() {
    let projection = element(
        PROJECTION,
        &[
            uint(PROJECTION_TYPE, 0),
            element(PROJECTION_POSE_ROLL, &(-90.0f32).to_be_bytes()),
        ]
        .concat(),
    );
    let bytes = matroska(&[uint(PIXEL_WIDTH, 0), uint(PIXEL_HEIGHT, 64), projection]);
    let geometry = parse(&bytes, bytes.len()).expect("fallback geometry returns default");
    assert_eq!(geometry.rotation, Rotation::None);
}

#[test]
fn trailing_empty_element_at_parent_end_preserves_video_geometry() {
    let bytes = matroska(&[
        uint(PIXEL_WIDTH, 64),
        uint(PIXEL_HEIGHT, 64),
        uint(DISPLAY_WIDTH, 128),
        uint(DISPLAY_HEIGHT, 64),
        element(&[0xec], &[]),
    ]);

    let geometry = parse(&bytes, bytes.len()).expect("the test header has a video track");

    assert_eq!(geometry.pixel_aspect_ratio, 2.0);
    assert_eq!(geometry.rotation, Rotation::None);
}
