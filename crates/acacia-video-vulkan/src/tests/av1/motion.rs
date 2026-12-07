use std::sync::Arc;

use acacia_video::{Demuxer, MemorySource};

use super::{parse_points, parse_updated_film_grain};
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
fn parse_updated_film_grain_reads_four_luma_coeffs_for_lag_one() {
    let seq = fixture_sequence();
    let bytes = pack_bits(&[
        (1, 4),   // num_y_points = 1
        (16, 8),  // point_y_value[0]
        (128, 8), // point_y_scaling[0]
        (0, 1),   // chroma_scaling_from_luma
        (0, 4),   // num_cb_points
        (0, 4),   // num_cr_points
        (0, 2),   // grain_scaling_minus_8
        (1, 2),   // ar_coeff_lag = 1 => 2 * 1 * (1 + 1) = 4 luma coeffs
        (1, 8),
        (2, 8),
        (3, 8),
        (4, 8),
        (1, 2), // ar_coeff_shift_minus_6
        (1, 2), // grain_scale_shift
        (1, 1), // overlap_flag
        (1, 1), // clip_to_restricted_range
    ]);
    let mut bits = BitReader::new(&bytes);
    let grain = parse_updated_film_grain(&mut bits, &seq, 42).expect("film grain with lag=1 parses");
    assert_eq!(&grain.ar_coeffs_y_plus_128[..4], &[1, 2, 3, 4]);
    assert!(grain.overlap_flag);
    assert!(grain.clip_to_restricted_range);
}

#[test]
fn parse_points_accepts_strictly_increasing_and_rejects_equal() {
    let bytes_ok = [10, 50, 20, 60];
    let mut values = [0_u8; 4];
    let mut scaling = [0_u8; 4];
    parse_points(&mut BitReader::new(&bytes_ok), 2, &mut values, &mut scaling, "point")
        .expect("strictly increasing points succeed");
    assert_eq!(&values[..2], &[10, 20]);

    let bytes_bad = [20, 50, 20, 60];
    assert!(parse_points(&mut BitReader::new(&bytes_bad), 2, &mut values, &mut scaling, "point").is_err());
}
