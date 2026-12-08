use std::sync::Arc;

use acacia_video::{Demuxer, MemorySource};

use super::consume_buffer_removal_times;
use crate::av1::BitReader;
use crate::av1::obu::codec_configuration;
use crate::av1::sequence::{DecoderModelInfo, OperatingPoint, SequenceHeader, parse_sequence_header};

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
