use super::{Quantization, parse_segmentation};
use crate::av1::BitReader;

#[test]
fn parse_segmentation_marks_all_segments_lossless_when_base_and_deltas_are_zero() {
    let quantization = Quantization {
        base_q_idx: 0,
        delta_q_y_dc: 0,
        delta_q_u_dc: 0,
        delta_q_u_ac: 0,
        delta_q_v_dc: 0,
        delta_q_v_ac: 0,
        using_qmatrix: false,
        diff_uv_delta: false,
        qm_y: 0,
        qm_u: 0,
        qm_v: 0,
    };
    let mut bits = BitReader::new(&[0x00]);
    let seg = parse_segmentation(&mut bits, &quantization, None).expect("disabled segmentation parses");
    assert_eq!(seg.lossless, [true; 8]);
}
