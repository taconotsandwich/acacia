use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::author::GeneratedAuthorMedia;
use crate::capability::{regeneration_summary, report_test_summary};
use crate::generate::{GeneratedFixture, GeneratedFixtures};
use crate::inspect::{self, MediaInspection};
use crate::manifest::{self, ProfileSet};
use crate::spec::{self, BitDepth, ColorPrimaries, ColorRange, Mutation};
use ffmpeg_next as ff;

mod author_media;
mod committed;

#[test]
fn regenerated_fixtures_have_the_properties_their_manifest_claims() {
    ff::init().expect("initialize FFmpeg for checked-in fixture regeneration");
    let directory = TempDirectory::new("checked-in").expect("create checked-in fixture directory");
    let requested = spec::checked_in_specs();
    let mut generated = crate::generate::generate_all(directory.path(), requested.clone())
        .expect("regenerate checked-in fixtures");
    crate::reference::generate_all(&mut generated).expect("generate checked-in rav1d references");
    manifest::write_manifest(
        directory.path(),
        &generated,
        &GeneratedAuthorMedia::default(),
        ProfileSet::CheckedIn,
    )
    .expect("write regenerated manifest");

    assert_requested_fixtures_are_accounted_for(&requested, &generated);
    for fixture in &generated.fixtures {
        assert_encoder_controls_are_recorded(fixture);
        if fixture.spec.mutation.is_some() {
            assert_mutation_stays_inside_a_video_packet(fixture);
            continue;
        }
        let inspection = inspect::inspect(&fixture.path)
            .unwrap_or_else(|error| panic!("inspect {}: {error}", fixture.spec.file));
        assert_video_properties(&fixture.spec, &inspection);
        assert_audio_properties(&fixture.spec, &inspection);
        if fixture.spec.file == "hardware_decode_256.webm" {
            assert_hardware_profile(&fixture.spec, &inspection);
        }
    }

    committed::assert_declined_committed_fixtures(&generated);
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
        "canonical fixture",
        &regenerated,
        &declined,
    ));

    let manifest = fs::read_to_string(directory.path().join(manifest::MANIFEST_FILE))
        .expect("read regenerated manifest");
    if !generated.fixtures.is_empty() {
        assert!(manifest.contains("\"preset\": 9"));
        assert!(manifest.contains("\"crf\": 35"));
        assert!(manifest.contains("\"svtav1_params\""));
    }
    if generated
        .fixtures
        .iter()
        .any(|fixture| fixture.spec.audio.is_some())
    {
        assert!(manifest.contains("\"sample_rate_hz\": 48000"));
        assert!(manifest.contains("\"mapping_family\""));
        assert!(manifest.contains("\"frame_samples\": 960"));
    }
    if generated
        .fixtures
        .iter()
        .any(|fixture| fixture.spec.file == "hardware_decode_256.webm")
    {
        assert!(manifest.contains("\"file\": \"hardware_decode_256.webm\""));
        assert!(manifest.contains("\"coded_dimensions\": [256, 256]"));
        assert!(manifest.contains("\"frame_count\": 6"));
        assert!(manifest.contains("\"compression\": \"predictive-rle-v1\""));
        assert!(manifest.contains("\"backend\": \"av1-software\""));
    }
}

#[test]
fn large_fixture_generation_does_not_depend_on_the_callers_stack() {
    if let Err(reason) = crate::large_fixture_support() {
        eprintln!("skipped large fixture stack regression: {reason}");
        return;
    }
    std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(|| {
            let result = crate::with_codec_stack(|| {
                let directory = TempDirectory::new("small-caller-stack").unwrap();
                let requested = spec::large_specs();
                let mut generated =
                    crate::generate::generate_all(directory.path(), requested.clone())?;
                crate::reference::generate_all(&mut generated)?;
                assert_requested_fixtures_are_accounted_for(&requested, &generated);
                assert_eq!(generated.fixtures.len(), 2);
                assert!(generated.fixtures.iter().all(|fixture| {
                    fixture
                        .reference
                        .as_ref()
                        .is_some_and(|reference| reference.path.is_file())
                }));
                Ok(())
            });
            if let Err(crate::RunError::Failure(error) | crate::RunError::Unavailable(error)) =
                result
            {
                panic!("generate fixtures from a small caller stack: {error}");
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn large_resolution_fixtures_are_generated_on_demand_when_the_encoder_is_available() {
    if let Err(reason) = crate::large_fixture_support() {
        eprintln!("skipped on-demand 1080p and 4K fixture generation: {reason}");
        return;
    }
    let directory = TempDirectory::new("large").expect("create large fixture directory");
    let requested = spec::large_specs();
    let mut generated = crate::generate::generate_all(directory.path(), requested.clone())
        .expect("generate on-demand 1080p and 4K fixtures");
    crate::reference::generate_all(&mut generated).expect("generate on-demand rav1d references");
    assert_requested_fixtures_are_accounted_for(&requested, &generated);
    for fixture in &generated.fixtures {
        let file = fixture.spec.file;
        let dimensions = match file {
            "full_hd.webm" => (1_920, 1_080),
            "ultra_hd.webm" => (3_840, 2_160),
            _ => panic!("unexpected large fixture {file}"),
        };
        let inspection = inspect::inspect(&fixture.path)
            .unwrap_or_else(|error| panic!("inspect {file}: {error}"));
        assert_eq!(inspection.video_codec, ff::codec::Id::AV1, "{file}");
        assert_eq!(inspection.video_frames.len(), 1, "{file}");
        assert_eq!(inspection.video_frames[0].dimensions, dimensions, "{file}");
        assert!(inspection.audio.is_none(), "{file}");
        let reference = fixture
            .reference
            .as_ref()
            .unwrap_or_else(|| panic!("{file} has a generated rav1d reference"));
        assert!(reference.path.is_file(), "{file}");
    }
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
        "large fixture",
        &regenerated,
        &declined,
    ));
}

fn assert_requested_fixtures_are_accounted_for(
    requested: &[spec::FixtureSpec],
    generated: &GeneratedFixtures,
) {
    assert_eq!(
        requested.len(),
        generated.fixtures.len() + generated.absent.len()
    );
    for omitted in &generated.absent {
        assert!(
            omitted.reason.contains("missing host FFmpeg")
                || (omitted.spec.file == "dynamic_resolution.webm"
                    && omitted.reason.contains("mid-stream resolution change")),
            "{}",
            omitted.reason
        );
    }
}

fn assert_encoder_controls_are_recorded(fixture: &GeneratedFixture) {
    assert_eq!(fixture.video_controls.encoder, "libsvtav1");
    assert_eq!(fixture.video_controls.crf, 35);
    assert!(!fixture.video_controls.svtav1_params.is_empty());
    assert_eq!(
        fixture.video_controls.preset,
        if fixture.spec.video.width >= 1_920 {
            11
        } else {
            9
        }
    );
    match (&fixture.audio_controls, fixture.spec.audio) {
        (Some(controls), Some(audio)) => {
            assert_eq!(controls.encoder, "libopus");
            assert_eq!(controls.sample_rate_hz, 48_000);
            assert_eq!(controls.bitrate_bps, usize::from(audio.channels) * 64_000);
            assert_eq!(controls.mapping_family, u8::from(audio.channels > 2));
            assert_eq!(controls.sample_format, "f32 packed");
            assert_eq!(controls.frame_samples, 960);
        }
        (None, None) => {}
        _ => panic!("audio controls disagree with {}", fixture.spec.file),
    }
}

fn assert_video_properties(spec: &spec::FixtureSpec, inspection: &MediaInspection) {
    let file = spec.file;
    assert_eq!(inspection.video_codec, ff::codec::Id::AV1, "{file}");
    assert_encoded_video_properties(spec, &inspection.video_packets);
    assert_eq!(
        inspection.video_frames.len(),
        spec.video.frames.len(),
        "{file} decoded frame count"
    );
    let expected_pts = spec
        .video
        .frames
        .iter()
        .map(|frame| Some(frame.pts_ms))
        .collect::<Vec<_>>();
    let frame_pts = inspection
        .video_frames
        .iter()
        .map(|frame| frame.pts_ms)
        .collect::<Vec<_>>();
    assert_eq!(frame_pts, expected_pts, "{file} decoded frame PTS");
    assert!(
        frame_pts.windows(2).all(|pair| pair[0] <= pair[1]),
        "{file} decoded frames are not in presentation order"
    );
    assert_dimensions(spec, inspection);
    assert_special_video_properties(spec, inspection);
}

fn assert_encoded_video_properties(
    spec: &spec::FixtureSpec,
    packets: &[inspect::PacketInspection],
) {
    let file = spec.file;
    assert_eq!(
        packets.len(),
        spec.video.frames.len(),
        "{file} packet count"
    );
    let expected_pts = spec
        .video
        .frames
        .iter()
        .map(|frame| Some(frame.pts_ms))
        .collect::<Vec<_>>();
    let packet_pts = packets
        .iter()
        .map(|packet| packet.pts_ms)
        .collect::<Vec<_>>();
    assert_eq!(packet_pts, expected_pts, "{file} packet PTS");
    let expected_durations = spec
        .video
        .frames
        .iter()
        .map(|frame| frame.duration_ms)
        .collect::<Vec<_>>();
    let actual_durations = packets
        .iter()
        .map(|packet| packet.duration_ms)
        .collect::<Vec<_>>();
    assert_eq!(actual_durations, expected_durations, "{file} durations");
    if file == "reordered_presentation.webm" {
        assert!(
            packets.iter().any(|packet| packet.shows_existing_frame),
            "reordered fixture has no AV1 show_existing_frame"
        );
    }
    if file == "long_gop.webm" {
        let keys = packets
            .iter()
            .enumerate()
            .filter_map(|(index, packet)| packet.key.then_some(index))
            .collect::<Vec<_>>();
        assert_eq!(keys, [0, 30, 60]);
    }
}

fn assert_hardware_profile(fixture: &spec::FixtureSpec, inspection: &MediaInspection) {
    let video = &fixture.video;
    assert_eq!((video.width, video.height), (256, 256));
    assert_eq!(video.frames.len(), 6);
    assert!(
        video
            .frames
            .iter()
            .enumerate()
            .all(|(index, frame)| frame.pts_ms == index as i64 * 40 && frame.duration_ms == 40)
    );
    let audio = fixture
        .audio
        .expect("hardware fixture carries an Opus track");
    assert_eq!(audio.channels, 2);
    assert_eq!(audio.start_ms, 0);
    assert_eq!(audio.duration_ms, 240);
    assert!(
        inspection
            .video_packets
            .iter()
            .any(|packet| packet.shows_existing_frame)
    );
    assert!(
        inspection
            .video_frames
            .iter()
            .all(|frame| frame.dimensions == (256, 256))
    );
}

fn assert_dimensions(fixture: &spec::FixtureSpec, inspection: &MediaInspection) {
    let spec = &fixture.video;
    let actual = inspection
        .video_frames
        .iter()
        .map(|frame| frame.dimensions)
        .collect::<Vec<_>>();
    let expected = spec
        .frames
        .iter()
        .enumerate()
        .map(|(index, _)| match spec.dynamic_resize {
            Some(resize) if index >= resize.event_frame => (
                spec.width * 8 / u32::from(resize.denominator),
                spec.height * 8 / u32::from(resize.denominator),
            ),
            _ => (spec.width, spec.height),
        })
        .collect::<Vec<_>>();
    assert_eq!(actual, expected, "{} dimensions", fixture.file);
}

fn assert_special_video_properties(fixture: &spec::FixtureSpec, inspection: &MediaInspection) {
    let file = fixture.file;
    assert_eq!(
        inspection.rotation_degrees_clockwise, fixture.video.rotation_degrees_clockwise,
        "{file} rotation"
    );
    if file == "non_square_pixels.webm" {
        assert_eq!(inspection.pixel_aspect_ratio, (2, 1));
    }
    let first = &inspection.video_frames[0];
    assert_eq!(
        first.color_range,
        match fixture.video.range {
            ColorRange::Limited => ff::color::Range::MPEG,
            ColorRange::Full => ff::color::Range::JPEG,
        },
        "{file} colour range"
    );
    assert_eq!(
        first.color_primaries,
        match fixture.video.primaries {
            ColorPrimaries::Bt601 => ff::color::Primaries::SMPTE170M,
            ColorPrimaries::Bt709 => ff::color::Primaries::BT709,
        },
        "{file} colour primaries"
    );
    assert_eq!(
        first.format,
        match fixture.video.bit_depth {
            BitDepth::Eight => ff::format::Pixel::YUV420P,
        },
        "{file} bit depth"
    );
    if file == "oversized_metadata.webm" {
        assert_eq!(
            inspection.metadata_comment_bytes,
            fixture.metadata_payload_bytes
        );
        let media_bytes = inspection
            .video_packets
            .iter()
            .map(|packet| packet.payload_bytes)
            .sum::<usize>();
        assert!(inspection.metadata_comment_bytes > media_bytes);
    }
}

fn assert_audio_properties(fixture: &spec::FixtureSpec, inspection: &MediaInspection) {
    let first_video_frame_ms = inspection
        .video_frames
        .first()
        .and_then(|frame| frame.pts_ms);
    assert_decoded_audio_properties(fixture, &inspection.audio, first_video_frame_ms);
}

fn assert_decoded_audio_properties(
    fixture: &spec::FixtureSpec,
    audio: &Option<inspect::AudioInspection>,
    first_video_frame_ms: Option<i64>,
) {
    let file = fixture.file;
    match (fixture.audio, audio) {
        (None, None) => {}
        (Some(spec), Some(audio)) => {
            assert_eq!(audio.codec, ff::codec::Id::OPUS, "{file}");
            assert_eq!(audio.channels, spec.channels, "{file}");
            assert_eq!(audio.sample_rate, 48_000, "{file}");
            let first_audio_sample = audio
                .first_sample_ms
                .expect("Opus decoder must report the first sample PTS");
            let first_video_frame =
                first_video_frame_ms.expect("AV1 decoder must report the first frame PTS");
            match file {
                "audio_leading_video.webm" => assert!(first_audio_sample < first_video_frame),
                "audio_trailing_video.webm" => assert!(first_audio_sample > first_video_frame),
                _ => {}
            }
            assert!(audio.first_packet_ms.is_some(), "{file}");
        }
        _ => panic!("audio stream presence disagrees with {file}"),
    }
}

fn assert_mutation_stays_inside_a_video_packet(fixture: &GeneratedFixture) {
    let mutation = fixture
        .applied_mutation
        .as_ref()
        .expect("mutated fixture records its byte ranges");
    assert!(mutation.packet_payload.contains(&mutation.byte_offset));
    assert!(mutation.affected_bytes.start >= mutation.packet_payload.start);
    assert!(mutation.affected_bytes.end <= mutation.packet_payload.end);
    let bytes = fs::read(&fixture.path).expect("read mutated fixture");
    match fixture.spec.mutation.expect("mutation spec") {
        Mutation::TruncateInsidePacket => {
            assert_eq!(bytes.len(), mutation.byte_offset);
            assert!(mutation.original_file_bytes > bytes.len());
        }
        Mutation::DamagePacketPayload => {
            assert_eq!(bytes.len(), mutation.original_file_bytes);
            let packets = crate::ebml::video_packet_payloads(&bytes)
                .expect("damaged fixture retains its Matroska structure");
            assert!(
                packets
                    .iter()
                    .any(|packet| packet.range.contains(&mutation.byte_offset))
            );
        }
    }
}

static NEXT_TEMP_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TempDirectory {
    path: PathBuf,
}

impl TempDirectory {
    fn new(label: &str) -> std::io::Result<Self> {
        loop {
            let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "acacia-video-fixtures-{label}-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
