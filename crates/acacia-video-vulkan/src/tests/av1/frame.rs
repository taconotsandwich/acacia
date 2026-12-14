use std::sync::Arc;

use acacia_video::{Demuxer, MemorySource};

use super::{ParsedHeader, consume_buffer_removal_times, parse_show_existing};
use crate::av1::motion::{FilmGrain, GlobalMotion};
use crate::av1::obu::codec_configuration;
use crate::av1::params::{LoopFilter, Segmentation};
use crate::av1::reference::{ReferenceMetadata, ReferenceState};
use crate::av1::sequence::{DecoderModelInfo, OperatingPoint, SequenceHeader, parse_sequence_header};
use crate::av1::{BitReader, FrameType, ParseError};

const MP4: &[u8] = include_bytes!("../../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4");

fn fixture_sequence() -> SequenceHeader {
    let demuxer = Demuxer::open(MemorySource::new(MP4), Arc::default()).expect("fixture opens");
    let config = codec_configuration(&demuxer.video().codec_configurations[0]).expect("config");
    let mut seq = None;
    for obu in super::super::scan_obus(config.obus).expect("obus") {
        if obu.kind == super::super::ObuType::SequenceHeader {
            seq = Some(parse_sequence_header(obu.payload).expect("seq"));
        }
    }
    seq.expect("sequence header")
}

#[test]
fn consume_buffer_removal_times_requires_both_temporal_and_spatial_layer_match() {
    let mut seq = fixture_sequence();
    seq.decoder_model_info = Some(DecoderModelInfo {
        buffer_delay_length: 8,
        num_units_in_decoding_tick: 1,
        buffer_removal_time_length: 8,
        frame_presentation_time_length: 8,
    });
    // idc = 1 matches temporal_id = 0 (bit 0) but misses spatial_id = 0 (bit 8).
    seq.operating_points = vec![OperatingPoint {
        idc: 1,
        level_idx: 0,
        tier: false,
        decoder_model_present: true,
        initial_display_delay_minus_1: None,
    }];
    let mut bits = BitReader::new(&[0b1000_0000]);
    let present = consume_buffer_removal_times(&mut bits, &seq, 0, 0).expect("non-matching spatial layer skips read");
    assert!(present);
    assert_eq!(bits.bit_position(), 1);
}

fn showable_reference(frame_id: u32) -> ReferenceMetadata {
    ReferenceMetadata {
        frame_type: FrameType::Key,
        showable_frame: true,
        frame_id,
        order_hint: 0,
        upscaled_width: 64,
        frame_width: 64,
        frame_height: 64,
        render_width: 64,
        render_height: 64,
        segmentation: Segmentation {
            enabled: false,
            update_map: false,
            temporal_update: false,
            update_data: false,
            feature_enabled: [0; 8],
            feature_data: [[0; 8]; 8],
            lossless: [true; 8],
        },
        loop_filter: LoopFilter {
            levels: [0; 4],
            sharpness: 0,
            delta_enabled: false,
            delta_update: false,
            update_ref_delta: 0,
            ref_deltas: [0; 8],
            update_mode_delta: 0,
            mode_deltas: [0; 2],
        },
        global_motion: GlobalMotion::default(),
        film_grain: FilmGrain::default(),
        disable_frame_end_update_cdf: false,
        order_hints: [0; 8],
        ref_frame_sign_bias: 0,
    }
}

#[test]
fn parse_show_existing_checks_display_frame_id_equality() {
    let mut seq = fixture_sequence();
    seq.frame_id_numbers_present = true;
    seq.frame_id_length = 4;
    seq.decoder_model_info = None;

    let mut references = ReferenceState::default();
    references.refresh(0b0000_0100, showable_reference(5));

    // frame_to_show_map_idx = 2 (0b010), display_frame_id = 5 (0b0101).
    let matching = parse_show_existing(&mut BitReader::new(&[0b0100_1010]), &seq, &references, 0, 0)
        .expect("matching display_frame_id succeeds");
    assert!(matches!(
        matching,
        ParsedHeader::ShowExisting(existing) if existing.slot == 2 && existing.frame_id == 5
    ));

    // frame_to_show_map_idx = 2 (0b010), display_frame_id = 6 (0b0110).
    let Err(error) = parse_show_existing(&mut BitReader::new(&[0b0100_1100]), &seq, &references, 0, 0) else {
        panic!("mismatched display_frame_id must fail");
    };
    assert_eq!(
        error,
        ParseError::ReferenceFrameIdMismatch {
            slot: 2,
            expected: 6,
            actual: 5,
        }
    );
}
