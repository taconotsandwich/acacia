use std::sync::Arc;

use acacia_video::{Demuxer, MemorySource};

use super::{find_earliest_backward, find_latest_forward, parse_reference_indices, parse_skip_mode, parse_superres};
use crate::av1::motion::{FilmGrain, GlobalMotion};
use crate::av1::obu::codec_configuration;
use crate::av1::params::{LoopFilter, Segmentation};
use crate::av1::reference::{ReferenceMetadata, ReferenceState};
use crate::av1::sequence::{SequenceHeader, parse_sequence_header};
use crate::av1::{BitReader, FrameType};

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

fn reference_entry(frame_id: u32, order_hint: u8) -> ReferenceMetadata {
    ReferenceMetadata {
        frame_type: FrameType::Key,
        showable_frame: true,
        frame_id,
        order_hint,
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

fn pack_bits(items: &[(u32, u8)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut cur = 0_u8;
    let mut used = 0_u8;
    for &(val, count) in items {
        for shift in (0..count).rev() {
            cur = (cur << 1) | (((val >> shift) & 1) as u8);
            used += 1;
            if used == 8 {
                bytes.push(cur);
                cur = 0;
                used = 0;
            }
        }
    }
    if used > 0 {
        bytes.push(cur << (8 - used));
    }
    bytes
}

#[test]
fn parse_reference_indices_adds_one_to_delta_frame_id() {
    let mut seq = fixture_sequence();
    seq.frame_id_numbers_present = true;
    seq.delta_frame_id_length = 4;
    seq.frame_id_length = 8;
    let mut state = ReferenceState::default();
    state.refresh(0x01, reference_entry(8, 0));

    let mut fields = vec![(0, 3); 7];
    for _ in 0..7 {
        fields.push((1, 4));
    }
    let bytes = pack_bits(&fields);
    let mut bits = BitReader::new(&bytes);
    let (indices, expected) = parse_reference_indices(&mut bits, &seq, &state, false, 0, 10)
        .expect("delta_frame_id_minus_1 = 1 resolves to delta 2 and frame_id 8");
    assert_eq!(indices, [0; 7]);
    assert_eq!(expected[0], 8);
}

#[test]
fn parse_superres_rounds_with_half_denominator() {
    let mut seq = fixture_sequence();
    seq.enable_superres = true;
    // use_superres = 1, coded_denom = 1 => denominator = 10; (64 * 8 + 5) / 10 = 51.
    let bytes = pack_bits(&[(1, 1), (1, 3)]);
    let mut bits = BitReader::new(&bytes);
    let size = parse_superres(&mut bits, &seq, 64, 64, 64, 64, false).expect("superres parses");
    assert_eq!(size.frame_width, 51);
}

#[test]
fn parse_skip_mode_keeps_first_slot_on_equal_positive_distance() {
    let mut seq = fixture_sequence();
    seq.enable_order_hint = true;
    seq.order_hint_bits = 8;
    let mut state = ReferenceState::default();
    state.refresh(0b001, reference_entry(0, 6));
    state.refresh(0b010, reference_entry(0, 14));
    state.refresh(0b100, reference_entry(0, 14));

    let mut bits = BitReader::new(&[0b1000_0000]);
    let refs = [0, 1, 2, 1, 1, 1, 1];
    let (present, pair) =
        parse_skip_mode(&mut bits, &seq, &state, FrameType::Inter, true, 10, &refs).expect("skip mode parses");
    assert!(present);
    assert_eq!(pair, [1, 2]);
}

#[test]
fn find_latest_forward_returns_none_or_largest_slot_below_center() {
    assert_eq!(find_latest_forward(&[10; 8], &[false; 8], 5), None);
    let shifted = [1, 2, 3, 4, 20, 20, 20, 20];
    assert_eq!(find_latest_forward(&shifted, &[false; 8], 10), Some(3));
}

#[test]
fn find_earliest_backward_ignores_used_and_forward_slots() {
    let shifted = [10, 12, 5, 20, 20, 20, 20, 20];
    let used = [true, false, false, false, false, false, false, false];
    assert_eq!(find_earliest_backward(&shifted, &used, 10), Some(1));

    let all_forward = [1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(find_earliest_backward(&all_forward, &used, 10), None);
}
