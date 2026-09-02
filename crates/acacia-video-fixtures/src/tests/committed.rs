use std::fs;
use std::path::PathBuf;

use ffmpeg_next as ff;
use serde_json::Value;

use super::{
    assert_decoded_audio_properties, assert_encoded_video_properties, assert_video_properties,
};
use crate::capability::{
    missing_capabilities_reason, DecoderCapability, FfmpegCapabilities, MissingCapability,
};
use crate::generate::{AbsentFixture, GeneratedFixtures};
use crate::inspect;
use crate::manifest;
use crate::spec::{self, Mutation, Prediction};

pub(super) fn assert_declined_committed_fixtures(generated: &GeneratedFixtures) {
    if generated.absent.is_empty() {
        return;
    }
    let directory =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures");
    let manifest = fs::read_to_string(directory.join(manifest::MANIFEST_FILE))
        .expect("read checked-in manifest for declined canonical regeneration");
    let manifest: Value =
        serde_json::from_str(&manifest).expect("parse checked-in fixture manifest");
    let entries = manifest["fixtures"]
        .as_array()
        .expect("checked-in manifest fixtures are an array");

    for absent in &generated.absent {
        let spec = &absent.spec;
        let entry = entries
            .iter()
            .find(|entry| entry["file"].as_str() == Some(spec.file))
            .unwrap_or_else(|| panic!("checked-in manifest has no fixture {}", spec.file));
        let path = directory.join(spec.file);
        let bytes = fs::read(&path)
            .unwrap_or_else(|error| panic!("read checked-in {}: {error}", path.display()));
        assert_eq!(
            crate::sha256::digest_hex(&bytes),
            entry["sha256"]
                .as_str()
                .expect("canonical manifest sha256 is a string"),
            "{} changed without its manifest",
            spec.file
        );
        assert_committed_manifest_claims(entry, spec, &bytes);
        let header = inspect::inspect_header(&path)
            .unwrap_or_else(|error| panic!("inspect checked-in {} header: {error}", spec.file));
        assert_eq!(header.container, "WebM", "{} container", spec.file);
        assert_eq!(
            header.video_codec,
            ff::codec::Id::AV1,
            "{} codec",
            spec.file
        );
        assert_eq!(
            header.audio_codec,
            spec.audio.map(|_| ff::codec::Id::OPUS),
            "{} audio codec",
            spec.file
        );
        assert_eq!(
            header.rotation_degrees_clockwise, spec.video.rotation_degrees_clockwise,
            "{} rotation",
            spec.file
        );
        assert_eq!(
            header.pixel_aspect_ratio, spec.video.pixel_aspect_ratio,
            "{} pixel aspect ratio",
            spec.file
        );
        assert_eq!(
            header.metadata_comment_bytes, spec.metadata_payload_bytes,
            "{} metadata payload",
            spec.file
        );

        let video_decoder_missing = absent
            .missing_capabilities
            .iter()
            .any(|capability| capability.is_decoder(DecoderCapability::Av1));
        let audio_decoder_missing = absent
            .missing_capabilities
            .iter()
            .any(|capability| capability.is_decoder(DecoderCapability::Opus));
        let packets = if spec.mutation.is_none() {
            let packets = inspect::inspect_video_packets(&path).unwrap_or_else(|error| {
                panic!("inspect checked-in {} packets: {error}", spec.file)
            });
            assert_encoded_video_properties(spec, &packets);
            Some(packets)
        } else {
            None
        };
        if !video_decoder_missing && spec.mutation.is_none() {
            let inspection = inspect::inspect_video(&path)
                .unwrap_or_else(|error| panic!("inspect checked-in {} video: {error}", spec.file));
            assert_video_properties(spec, &inspection);
        }
        if !audio_decoder_missing && spec.mutation.is_none() {
            let audio = inspect::inspect_audio(&path)
                .unwrap_or_else(|error| panic!("inspect checked-in {} audio: {error}", spec.file));
            let first_video_packet_ms = packets
                .as_ref()
                .and_then(|packets| packets.first())
                .and_then(|packet| packet.pts_ms);
            assert_decoded_audio_properties(spec, &audio, first_video_packet_ms);
        }
    }
}

fn assert_committed_manifest_claims(entry: &Value, spec: &spec::FixtureSpec, bytes: &[u8]) {
    let parameters = &entry["parameters"];
    let expected_aspect = format!(
        "{}:{}",
        spec.video.pixel_aspect_ratio.0, spec.video.pixel_aspect_ratio.1
    );
    assert_eq!(
        entry["file"].as_str(),
        Some(spec.file),
        "{} file",
        spec.file
    );
    assert_eq!(
        entry["purpose"].as_str(),
        Some(spec.purpose),
        "{} purpose",
        spec.file
    );
    for library in ["libavcodec", "libavformat"] {
        assert!(
            entry["libraries"][library]
                .as_str()
                .is_some_and(|version| !version.is_empty()),
            "{} {library} provenance",
            spec.file
        );
    }
    assert_eq!(
        parameters["container"].as_str(),
        Some("WebM"),
        "{} container claim",
        spec.file
    );
    // Both the claim and the bytes are judged against the spec rather than
    // against each other, so media that drifted from what the generator would
    // now produce fails here instead of agreeing with a manifest that drifted
    // with it.
    assert_eq!(
        parameters["container_live_mode"].as_bool(),
        Some(spec.container_live_mode),
        "{} live-mode claim",
        spec.file
    );
    assert_eq!(
        crate::ebml::segment_uses_unknown_size(bytes)
            .unwrap_or_else(|error| panic!("inspect {} Segment size: {error}", spec.file)),
        spec.container_live_mode,
        "{} live-mode bytes",
        spec.file
    );
    assert_eq!(
        parameters["video_codec"].as_str(),
        Some("AV1"),
        "{} video codec claim",
        spec.file
    );
    assert_eq!(
        parameters["video_encoder"].as_str(),
        Some("libsvtav1"),
        "{} video encoder claim",
        spec.file
    );
    assert_video_encoder_controls(parameters, spec);
    assert_eq!(
        json_u64_array(&parameters["coded_dimensions"]),
        [u64::from(spec.video.width), u64::from(spec.video.height)],
        "{} coded dimensions claim",
        spec.file
    );
    assert_eq!(
        crate::ebml::video_coded_dimensions(bytes)
            .unwrap_or_else(|error| panic!("inspect {} coded dimensions: {error}", spec.file)),
        (spec.video.width, spec.video.height),
        "{} coded dimensions",
        spec.file
    );
    assert_eq!(
        parameters["frame_count"].as_u64(),
        Some(spec.video.frames.len() as u64),
        "{} frame count claim",
        spec.file
    );
    assert_eq!(
        json_i64_array(&parameters["presentation_timestamps_ms"]),
        spec.video
            .frames
            .iter()
            .map(|frame| frame.pts_ms)
            .collect::<Vec<_>>(),
        "{} presentation timestamps claim",
        spec.file
    );
    assert_eq!(
        json_i64_array(&parameters["frame_durations_ms"]),
        spec.video
            .frames
            .iter()
            .map(|frame| frame.duration_ms)
            .collect::<Vec<_>>(),
        "{} frame durations claim",
        spec.file
    );
    assert_eq!(
        parameters["gop_frames"].as_u64(),
        Some(u64::from(spec.video.gop)),
        "{} GOP claim",
        spec.file
    );
    assert_eq!(
        parameters["reordering"].as_str(),
        Some(spec.video.prediction.to_string().as_str()),
        "{} reordering claim",
        spec.file
    );
    assert_eq!(
        parameters["rotation_degrees_clockwise"].as_u64(),
        spec.video.rotation_degrees_clockwise.map(u64::from),
        "{} rotation claim",
        spec.file
    );
    assert_eq!(
        parameters["pixel_aspect_ratio"].as_str(),
        Some(expected_aspect.as_str()),
        "{} pixel aspect claim",
        spec.file
    );
    assert_eq!(
        parameters["color_range"].as_str(),
        Some(spec.video.range.to_string().as_str()),
        "{} color range claim",
        spec.file
    );
    assert_eq!(
        parameters["color_primaries"].as_str(),
        Some(spec.video.primaries.to_string().as_str()),
        "{} color primaries claim",
        spec.file
    );
    assert_eq!(
        parameters["bit_depth"].as_u64(),
        Some(u64::from(spec.video.bit_depth.bits())),
        "{} bit depth claim",
        spec.file
    );
    assert_dynamic_resize_claim(parameters, spec);
    assert_audio_claims(parameters, spec);
    assert_mutation_claim(parameters, spec, bytes);
    assert_eq!(
        parameters["metadata_payload_bytes"].as_u64(),
        Some(spec.metadata_payload_bytes as u64),
        "{} metadata claim",
        spec.file
    );
}

fn assert_video_encoder_controls(parameters: &Value, spec: &spec::FixtureSpec) {
    let controls = &parameters["video_encoder_controls"];
    assert_eq!(
        controls["preset"].as_u64(),
        Some(if spec.video.width >= 1_920 { 11 } else { 9 }),
        "{} video preset claim",
        spec.file
    );
    assert_eq!(
        controls["crf"].as_u64(),
        Some(35),
        "{} video CRF claim",
        spec.file
    );
    assert_eq!(
        controls["svtav1_params"].as_str(),
        Some(expected_svtav1_parameters(spec).as_str()),
        "{} SVT-AV1 controls claim",
        spec.file
    );
}

fn expected_svtav1_parameters(spec: &spec::FixtureSpec) -> String {
    if let Some(resize) = spec.video.dynamic_resize {
        return format!(
            "keyint={}:irefresh-type=2:pred-struct=2:resize-mode=4:frame-resz-events={}:frame-resz-denoms={}",
            spec.video.gop, resize.event_frame, resize.denominator
        );
    }
    match spec.video.prediction {
        Prediction::LowDelay => format!("keyint={}:irefresh-type=2:pred-struct=1", spec.video.gop),
        Prediction::ShowExistingFrames => format!(
            "keyint={}:irefresh-type=2:pred-struct=2:hierarchical-levels=2:enable-tf=1:enable-overlays=1",
            spec.video.gop
        ),
    }
}

fn assert_dynamic_resize_claim(parameters: &Value, spec: &spec::FixtureSpec) {
    let claim = &parameters["dynamic_resize"];
    let Some(resize) = spec.video.dynamic_resize else {
        assert!(claim.is_null(), "{} dynamic-resize claim", spec.file);
        return;
    };
    assert_eq!(
        claim["event_frame"].as_u64(),
        Some(resize.event_frame as u64),
        "{} resize event claim",
        spec.file
    );
    assert_eq!(
        json_u64_array(&claim["coded_dimensions_after_event"]),
        [
            u64::from(spec.video.width * 8 / u32::from(resize.denominator)),
            u64::from(spec.video.height * 8 / u32::from(resize.denominator)),
        ],
        "{} resized dimensions claim",
        spec.file
    );
}

fn assert_audio_claims(parameters: &Value, spec: &spec::FixtureSpec) {
    assert_eq!(
        parameters["audio_codec"].as_str(),
        spec.audio.map(|_| "Opus"),
        "{} audio codec claim",
        spec.file
    );
    assert_eq!(
        parameters["audio_encoder"].as_str(),
        spec.audio.map(|_| "libopus"),
        "{} audio encoder claim",
        spec.file
    );
    assert_eq!(
        parameters["audio_start_ms"].as_i64(),
        spec.audio.map(|audio| audio.start_ms),
        "{} audio start claim",
        spec.file
    );
    assert_eq!(
        parameters["audio_duration_ms"].as_u64(),
        spec.audio.map(|audio| u64::from(audio.duration_ms)),
        "{} audio duration claim",
        spec.file
    );
    assert_eq!(
        parameters["audio_channels"].as_u64(),
        spec.audio.map(|audio| u64::from(audio.channels)),
        "{} audio channels claim",
        spec.file
    );
    let controls = &parameters["audio_encoder_controls"];
    let Some(audio) = spec.audio else {
        assert!(controls.is_null(), "{} audio controls claim", spec.file);
        return;
    };
    assert_eq!(
        controls["sample_rate_hz"].as_u64(),
        Some(48_000),
        "{} audio sample-rate claim",
        spec.file
    );
    assert_eq!(
        controls["bitrate_bps"].as_u64(),
        Some(u64::from(audio.channels) * 64_000),
        "{} audio bitrate claim",
        spec.file
    );
    assert_eq!(
        controls["mapping_family"].as_u64(),
        Some(u64::from(audio.channels > 2)),
        "{} Opus mapping claim",
        spec.file
    );
    assert_eq!(
        controls["sample_format"].as_str(),
        Some("f32 packed"),
        "{} audio sample-format claim",
        spec.file
    );
    assert_eq!(
        controls["frame_samples"].as_u64(),
        Some(960),
        "{} audio frame-size claim",
        spec.file
    );
}

fn assert_mutation_claim(parameters: &Value, spec: &spec::FixtureSpec, bytes: &[u8]) {
    let expected = spec.mutation.map(|mutation| mutation.to_string());
    assert_eq!(
        parameters["mutation"].as_str(),
        expected.as_deref(),
        "{} mutation claim",
        spec.file
    );
    let offset = parameters["mutation_byte_offset"].as_u64();
    match (spec.mutation, offset) {
        (None, None) => {}
        (Some(Mutation::TruncateInsidePacket), Some(offset)) => {
            let offset = usize::try_from(offset).expect("mutation offset fits usize");
            assert_eq!(offset, bytes.len(), "{} truncation offset", spec.file);
            let packet = crate::ebml::truncated_video_packet_payload(bytes)
                .unwrap_or_else(|error| panic!("locate {} truncated packet: {error}", spec.file));
            assert!(
                packet.contains(&offset),
                "{} EOF is outside its declared video packet payload",
                spec.file
            );
        }
        (Some(Mutation::DamagePacketPayload), Some(offset)) => {
            let offset = usize::try_from(offset).expect("mutation offset fits usize");
            let packets = crate::ebml::video_packet_payloads(bytes)
                .unwrap_or_else(|error| panic!("locate {} damaged packets: {error}", spec.file));
            assert!(
                packets.iter().any(|packet| packet.range.contains(&offset)),
                "{} damage offset is outside video packet payloads",
                spec.file
            );
        }
        _ => panic!(
            "{} mutation offset claim disagrees with its specification",
            spec.file
        ),
    }
}

fn json_i64_array(value: &Value) -> Vec<i64> {
    value
        .as_array()
        .expect("manifest integer claim is an array")
        .iter()
        .map(|value| value.as_i64().expect("manifest array value is an integer"))
        .collect()
}

fn json_u64_array(value: &Value) -> Vec<u64> {
    value
        .as_array()
        .expect("manifest unsigned claim is an array")
        .iter()
        .map(|value| value.as_u64().expect("manifest array value is unsigned"))
        .collect()
}

struct SimulatedGap {
    decoder: Option<DecoderCapability>,
    encoder: Option<&'static str>,
}

impl FfmpegCapabilities for SimulatedGap {
    fn has_decoder(&self, decoder: DecoderCapability) -> bool {
        self.decoder != Some(decoder)
    }

    fn has_encoder(&self, encoder: &str) -> bool {
        self.encoder != Some(encoder)
    }

    fn has_muxer(&self, _muxer: &str) -> bool {
        true
    }
}

#[test]
fn simulated_capability_gaps_retain_all_available_committed_evidence() {
    ff::init().expect("initialize FFmpeg for simulated committed-fixture gaps");
    let absent = [
        declined_fixture(
            "audio_leading_video.webm",
            SimulatedGap {
                decoder: Some(DecoderCapability::Av1),
                encoder: None,
            },
        ),
        declined_fixture(
            "audio_trailing_video.webm",
            SimulatedGap {
                decoder: Some(DecoderCapability::Opus),
                encoder: None,
            },
        ),
        declined_fixture(
            "truncated.webm",
            SimulatedGap {
                decoder: None,
                encoder: Some("libsvtav1"),
            },
        ),
        declined_fixture(
            "damaged.webm",
            SimulatedGap {
                decoder: None,
                encoder: Some("libsvtav1"),
            },
        ),
    ]
    .into_iter()
    .collect();
    assert_declined_committed_fixtures(&GeneratedFixtures {
        fixtures: Vec::new(),
        absent,
    });
}

fn declined_fixture(file: &str, capabilities: SimulatedGap) -> AbsentFixture {
    let spec = spec::checked_in_specs()
        .into_iter()
        .find(|spec| spec.file == file)
        .unwrap_or_else(|| panic!("canonical fixture specification has no {file}"));
    let missing: Vec<MissingCapability> = spec.ffmpeg_requirements.missing(&capabilities);
    assert!(!missing.is_empty(), "simulated gap did not decline {file}");
    AbsentFixture {
        spec,
        reason: missing_capabilities_reason(&missing),
        missing_capabilities: missing,
    }
}
