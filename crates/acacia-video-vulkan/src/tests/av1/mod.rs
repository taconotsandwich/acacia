use std::sync::Arc;

use acacia_video::{Demuxer, MemorySource};

use crate::av1::{
    FrameType, ParsedFrame, Parser, Picture, ReferenceSlotError, ReferenceSlots, SequenceHeader,
    test_support,
};

const WEBM: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_opus.webm");
const MP4: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4");
const HARDWARE: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/hardware_decode_256.webm");

fn fixture_configuration() -> Vec<u8> {
    Demuxer::open(MemorySource::new(MP4), Arc::default())
        .expect("fixture container opens")
        .video()
        .codec_configurations[0]
        .clone()
}

struct ParsedFixture {
    configuration_sequence: SequenceHeader,
    packet_sequences: Vec<SequenceHeader>,
    pictures: Vec<Picture>,
    shown_existing_slots: Vec<u8>,
    shown_existing_refreshes: Vec<u8>,
    shown_existing_order_hints: Vec<u8>,
}

fn parse_fixture(bytes: &'static [u8]) -> ParsedFixture {
    let mut demuxer =
        Demuxer::open(MemorySource::new(bytes), Arc::default()).expect("fixture container opens");
    let configuration = demuxer.video().codec_configurations[0].clone();
    let mut parser = Parser::new();
    let configuration_sequence = parser
        .parse_configuration(&configuration)
        .expect("configuration parses")
        .into_iter()
        .next()
        .expect("configuration has a sequence header");
    let mut packet_sequences = Vec::new();
    let mut pictures = Vec::new();
    let mut shown_existing_slots = Vec::new();
    let mut shown_existing_refreshes = Vec::new();
    let mut shown_existing_order_hints = Vec::new();
    while let Some(packet) = demuxer.next_video_packet().expect("packet demuxes") {
        let parsed = parser.parse_packet(&packet.data).expect("packet parses");
        packet_sequences.extend(parsed.sequence_headers);
        for frame in parsed.frames {
            match frame {
                ParsedFrame::Coded(picture) => pictures.push(*picture),
                ParsedFrame::ShowExisting(existing) => {
                    shown_existing_slots.push(existing.slot);
                    shown_existing_refreshes.push(existing.refresh_frame_flags);
                    shown_existing_order_hints.push(existing.order_hint);
                }
            }
        }
    }
    ParsedFixture {
        configuration_sequence,
        packet_sequences,
        pictures,
        shown_existing_slots,
        shown_existing_refreshes,
        shown_existing_order_hints,
    }
}

fn assert_main_64x64_sequence(sequence: &SequenceHeader) {
    assert_eq!(sequence.profile, 0);
    assert_eq!(sequence.max_frame_width, 64);
    assert_eq!(sequence.max_frame_height, 64);
    assert_eq!(sequence.color_config.bit_depth, 8);
    assert!(!sequence.color_config.mono_chrome);
    assert!(sequence.color_config.subsampling_x);
    assert!(sequence.color_config.subsampling_y);
    assert_eq!(sequence.frame_width_bits, 6);
    assert_eq!(sequence.frame_height_bits, 6);
    assert!(sequence.enable_order_hint);
}

/// Both container formats carry the same AV1 configuration record, but their
/// packetization is independent; parsing both guards both scanner entry paths.
#[test]
fn both_fixture_configuration_records_describe_the_main_64_by_64_sequence() {
    for fixture in [parse_fixture(WEBM), parse_fixture(MP4)] {
        assert_main_64x64_sequence(&fixture.configuration_sequence);
        assert!(!fixture.configuration_sequence.enable_cdef);
        assert!(!fixture.configuration_sequence.enable_restoration);
        assert_eq!(fixture.packet_sequences.len(), 1);
        assert_main_64x64_sequence(&fixture.packet_sequences[0]);
        assert!(fixture.packet_sequences[0].enable_cdef);
        assert!(!fixture.packet_sequences[0].enable_restoration);
    }
}

#[test]
fn both_fixtures_parse_hidden_and_visible_frames_in_decode_order() {
    for fixture in [parse_fixture(WEBM), parse_fixture(MP4)] {
        assert_eq!(fixture.pictures.len(), 6);
        assert_eq!(fixture.pictures[0].frame_type, FrameType::Key);
        assert!(fixture.pictures[0].show_frame);
        assert_eq!(fixture.pictures[0].refresh_frame_flags, 0xff);
        assert!(
            fixture.pictures[1..]
                .iter()
                .all(|picture| picture.frame_type == FrameType::Inter)
        );
        assert_eq!(
            fixture
                .pictures
                .iter()
                .filter(|picture| picture.show_frame)
                .count(),
            4
        );
        assert_eq!(
            fixture
                .pictures
                .iter()
                .filter(|picture| !picture.show_frame)
                .count(),
            2
        );
        assert!(
            fixture
                .pictures
                .iter()
                .all(|picture| picture.tiles.len() == picture.tile_info.tile_count())
        );
    }
}

#[test]
fn both_fixtures_apply_reference_refreshes_and_show_existing_frames() {
    for fixture in [parse_fixture(WEBM), parse_fixture(MP4)] {
        let refreshes: Vec<u8> = fixture
            .pictures
            .iter()
            .map(|picture| picture.refresh_frame_flags)
            .collect();
        assert_eq!(refreshes, [0xff, 0x02, 0x10, 0x00, 0x00, 0x00]);
        assert_eq!(fixture.shown_existing_slots, [4, 1]);
        assert_eq!(fixture.shown_existing_refreshes, [0, 0]);
        assert_eq!(fixture.shown_existing_order_hints, [2, 4]);
        assert_eq!(
            fixture
                .pictures
                .iter()
                .map(|picture| picture.order_hint)
                .collect::<Vec<_>>(),
            [0, 4, 2, 1, 3, 5]
        );
    }
}

#[test]
fn the_hardware_fixture_uses_a_supported_256_by_256_sequence() {
    let fixture = parse_fixture(HARDWARE);
    let sequence = &fixture.configuration_sequence;
    assert_eq!(sequence.profile, 0);
    assert_eq!(sequence.operating_point_level(), 0);
    assert_eq!(
        (sequence.max_frame_width, sequence.max_frame_height),
        (256, 256)
    );
    assert_eq!(sequence.color_config.bit_depth, 8);
    assert!(sequence.color_config.subsampling_x);
    assert!(sequence.color_config.subsampling_y);
    assert!(!fixture.shown_existing_slots.is_empty());
    let displayed = fixture
        .pictures
        .iter()
        .filter(|picture| picture.show_frame)
        .count()
        + fixture.shown_existing_slots.len();
    assert_eq!(displayed, 6);
}

#[test]
fn the_standard_video_views_point_to_owned_subordinate_state() {
    let fixture = parse_fixture(WEBM);
    let sequence = fixture
        .configuration_sequence
        .std_header()
        .expect("standard sequence header builds");
    assert_eq!(sequence.header().max_frame_width_minus_1, 63);
    assert!(!sequence.header().pColorConfig.is_null());

    let picture = fixture.pictures[0].std_picture_info();
    assert!(!picture.picture_info().pTileInfo.is_null());
    assert!(!picture.picture_info().pQuantization.is_null());
    assert!(picture.picture_info().pFilmGrain.is_null());
    assert_eq!(picture.tile_offsets().len(), 1);
    assert_eq!(picture.tile_sizes().len(), 1);
    assert_eq!(picture.reference_info().frame_type, FrameType::Key as u8);
}

#[test]
fn a_named_reference_to_an_unfilled_dpb_slot_is_reported_as_a_bug() {
    let slots = ReferenceSlots::<u32>::default();
    let error = slots
        .resolve_references(&[3, 0, 0, 0, 0, 0, 0])
        .expect_err("LAST_FRAME slot was never filled");
    assert!(matches!(
        error,
        ReferenceSlotError::UnfilledReference { av1_slot: 3, .. }
    ));
    assert_eq!(
        error.to_string(),
        "LAST_FRAME references unfilled AV1 DPB slot 3"
    );
}

#[test]
fn refresh_flags_replace_only_the_named_av1_dpb_slots() {
    let mut slots = ReferenceSlots::<u32>::default();
    slots.refresh(0xff, 10);
    slots.refresh(0x12, 20);
    assert_eq!(slots.get(0), Some(&10));
    assert_eq!(slots.get(1), Some(&20));
    assert_eq!(slots.get(4), Some(&20));
    assert_eq!(slots.get(7), Some(&10));
    assert_eq!(slots.show_existing(4).expect("slot 4 is populated"), 20);
}

#[test]
fn signed_segmentation_features_use_a_magnitude_followed_by_a_sign() {
    assert_eq!(
        test_support::segmentation_feature(&[0x05, 0x80], 8, true)
            .expect("negative feature parses"),
        -5
    );
    assert_eq!(
        test_support::segmentation_feature(&[0x05, 0x00], 8, true)
            .expect("positive feature parses"),
        5
    );
}

#[test]
fn cdef_secondary_strengths_keep_the_raw_two_bit_values() {
    let strengths: Vec<u8> = (0..=3).map(test_support::cdef_secondary_strength).collect();
    assert_eq!(strengths, [0, 1, 2, 3]);
}

#[test]
fn enabled_zero_width_segmentation_features_keep_zero_data() {
    let (enabled, data) = test_support::segmentation_features(&[0x02, 0, 0, 0, 0, 0, 0, 0])
        .expect("all feature flags parse");
    assert_eq!(enabled[0], 1 << 6);
    assert_eq!(data[0][6], 0);
}

#[test]
fn loop_restoration_maps_syntax_values_to_std_video_values() {
    let mut sequence = parse_fixture(WEBM).configuration_sequence;
    sequence.enable_restoration = true;
    let parsed = test_support::loop_restoration(&[0x6c], &sequence, false, false)
        .expect("restoration parameters parse");
    assert_eq!(parsed.0, [3, 1, 2]);
    assert_eq!(parsed.1, [1, 1, 1]);
}

#[test]
fn all_lossless_frames_do_not_read_loop_restoration_syntax() {
    let mut sequence = parse_fixture(WEBM).configuration_sequence;
    sequence.enable_restoration = true;
    let parsed = test_support::loop_restoration(&[], &sequence, true, false)
        .expect("all-lossless restoration defaults without consuming bits");
    assert_eq!(parsed, ([0; 3], [0; 3]));
}

#[test]
fn subexponential_final_symbols_use_the_remaining_symbol_count() {
    let parsed = test_support::subexp(&[0xdf], 64, 3).expect("subexponential value parses");
    assert_eq!(parsed, (31, 7));
}

#[test]
fn high_reference_subexponential_values_recenter_inside_the_symbol_range() {
    let value =
        test_support::signed_subexp(&[0x60], 5, 3).expect("signed subexponential value parses");
    assert_eq!(value, 2);
}

#[test]
fn signed_subexponentials_include_the_positive_endpoint() {
    let value =
        test_support::signed_subexp(&[0xe0], 0, 1).expect("positive signed endpoint parses");
    assert_eq!(value, 2);
}

#[test]
fn film_grain_coefficients_preserve_their_eight_bit_syntax_pattern() {
    assert_eq!(
        test_support::grain_coefficient(&[0x80]).expect("coefficient parses"),
        -128
    );
    assert_eq!(
        test_support::grain_coefficient(&[0xff]).expect("coefficient parses"),
        -1
    );
}

#[test]
fn combined_frame_obus_require_zero_byte_alignment_padding() {
    assert_eq!(
        test_support::frame_obu_alignment(&[0xa0], 3).expect("zero padding is valid"),
        1
    );
    let error =
        test_support::frame_obu_alignment(&[0xb0], 3).expect_err("one alignment bit is non-zero");
    assert_eq!(
        error.to_string(),
        "invalid AV1 OBU_FRAME byte alignment: non-zero byte_alignment() padding"
    );
}

#[test]
fn tile_groups_require_zero_byte_alignment_padding() {
    let error =
        test_support::tile_group(&[0xb0]).expect_err("tile-group alignment contains a one bit");
    assert_eq!(
        error.to_string(),
        "invalid AV1 tile group byte_alignment: non-zero byte_alignment() padding"
    );
}

#[test]
fn an_empty_config_obus_section_is_valid() {
    let mut configuration = fixture_configuration();
    configuration.truncate(4);
    let parsed = Parser::new()
        .parse_configuration(&configuration)
        .expect("an empty configOBUs section is permitted");
    assert!(parsed.is_empty());
}

#[test]
fn an_absent_initial_presentation_delay_requires_zero_reserved_bits() {
    let mut configuration = fixture_configuration();
    assert_eq!(configuration[3] & 0x10, 0);
    configuration[3] |= 1;
    let error = Parser::new()
        .parse_configuration(&configuration)
        .expect_err("reserved_4bits are non-zero");
    assert_eq!(
        error.to_string(),
        "invalid AV1 codec configuration: reserved_4bits are non-zero when initial presentation delay is absent"
    );
}

#[test]
fn every_configuration_obu_requires_its_own_size_field() {
    let mut configuration = fixture_configuration();
    configuration[4] &= !0x02;
    let mut parser = Parser::new();
    let error = parser
        .parse_configuration(&configuration)
        .expect_err("configOBU has no size field");
    assert_eq!(
        error.to_string(),
        "invalid AV1 codec configuration: configOBU at byte 0 has obu_has_size_field equal to zero"
    );
    assert!(parser.sequence().is_none());
}

#[test]
fn configuration_fields_must_match_each_sequence_header() {
    let mut configuration = fixture_configuration();
    configuration[1] ^= 0x20;
    let error = Parser::new()
        .parse_configuration(&configuration)
        .expect_err("configuration profile disagrees with sequence header");
    assert_eq!(
        error.to_string(),
        "invalid AV1 codec configuration: seq_profile 1 does not match sequence header 0"
    );
}

#[test]
fn sequence_headers_reject_bytes_after_their_trailing_bits() {
    let mut configuration = fixture_configuration();
    assert_eq!(configuration[5] & 0x80, 0);
    configuration[5] += 1;
    configuration.push(0);
    let error = Parser::new()
        .parse_configuration(&configuration)
        .expect_err("sequence payload has an extra byte");
    assert_eq!(
        error.to_string(),
        "invalid AV1 sequence_header_obu trailing bits: bytes remain after obu_trailing_bits"
    );
}

#[test]
fn packet_layer_preflight_happens_before_sequence_state_changes() {
    let configuration = fixture_configuration();
    let mut packet = configuration[4..].to_vec();
    packet.extend_from_slice(&[0x7e, 0x20, 0]);
    let mut parser = Parser::new();
    let error = parser
        .parse_packet(&packet)
        .expect_err("later temporal layer is unsupported");
    assert!(
        error
            .to_string()
            .contains("temporal/spatial scalability is not supported")
    );
    assert!(parser.sequence().is_none());
}

#[test]
fn every_fixture_packet_truncation_returns_a_result_without_panicking() {
    for bytes in [WEBM, MP4] {
        let mut demuxer = Demuxer::open(MemorySource::new(bytes), Arc::default())
            .expect("fixture container opens");
        let configuration = demuxer.video().codec_configurations[0].clone();
        let packet = demuxer
            .next_video_packet()
            .expect("first packet demuxes")
            .expect("fixture has a video packet");
        for end in 0..=packet.data.len() {
            let mut parser = Parser::new();
            parser
                .parse_configuration(&configuration)
                .expect("fixture configuration parses");
            drop(parser.parse_packet(&packet.data[..end]));
        }
    }
}

#[test]
fn a_nonzero_obu_layer_is_declined_instead_of_mixing_reference_state() {
    let error = Parser::new()
        .parse_packet(&[0x7e, 0x20, 0x00])
        .expect_err("temporal layer one is unsupported");
    assert_eq!(
        error.to_string(),
        "unsupported AV1 sequence: temporal/spatial scalability is not supported; OBU at byte 0 reports temporal_id 1 and spatial_id 0"
    );
}
