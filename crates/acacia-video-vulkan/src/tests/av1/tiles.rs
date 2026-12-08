use std::sync::Arc;

use acacia_video::{Demuxer, MemorySource};

use super::parse_tile_info;
use crate::av1::BitReader;
use crate::av1::obu::codec_configuration;
use crate::av1::sequence::{SequenceHeader, parse_sequence_header};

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
fn non_uniform_tile_info_subtracts_start_offset() {
    let seq = fixture_sequence();
    // uniform=0, col width=2 (ns(2): 1 -> 1 bit '1'), row height=2 (ns(2): 1 -> 1 bit '1').
    let bytes = pack_bits(&[(0, 1), (1, 1), (1, 1)]);
    let mut bits = BitReader::new(&bytes);
    let info = parse_tile_info(&mut bits, &seq, 128, 128).expect("non-uniform tiles parse");
    assert_eq!((info.cols, info.rows), (1, 1));
    assert!(!info.uniform_spacing);
}

#[test]
fn uniform_two_by_two_tiles_sum_log2_cols_and_rows_for_context_id() {
    let seq = fixture_sequence();
    // uniform=1, increment_cols=1, increment_rows=1,
    // context_update_tile_id=3 (2 bits), tile_size_bytes_minus_1=1 (2 bits).
    let bytes = pack_bits(&[(1, 1), (1, 1), (1, 1), (3, 2), (1, 2)]);
    let mut bits = BitReader::new(&bytes);
    let info = parse_tile_info(&mut bits, &seq, 128, 128).expect("2x2 uniform tiles parse");
    assert_eq!((info.cols, info.rows), (2, 2));
    assert_eq!(info.context_update_tile_id, 3);
    assert_eq!(info.tile_size_bytes, 2);
}
