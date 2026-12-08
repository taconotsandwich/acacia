use super::parse_operating_points;
use crate::av1::BitReader;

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
fn parse_operating_points_adds_one_to_frame_presentation_time_length() {
    let bytes = pack_bits(&[
        (1, 1),  // timing_info_present_flag
        (1, 32), // num_units_in_display_tick
        (1, 32), // time_scale
        (0, 1),  // equal_picture_interval
        (1, 1),  // decoder_model_info_present_flag
        (3, 5),  // buffer_delay_length_minus_1
        (1, 32), // num_units_in_decoding_tick
        (3, 5),  // buffer_removal_time_length_minus_1
        (4, 5),  // frame_presentation_time_length_minus_1 => +1 = 5
        (0, 1),  // initial_display_delay_present_flag
        (0, 5),  // operating_points_cnt_minus_1 => 1 point
        (0, 12), // operating_point_idc
        (0, 5),  // seq_level_idx
        (0, 1),  // decoder_model_present_for_this_op
    ]);
    let mut bits = BitReader::new(&bytes);
    let (_, model, _, _) = parse_operating_points(&mut bits).expect("operating points parse");
    let model = model.expect("decoder model info present");
    assert_eq!(model.frame_presentation_time_length, 5);
}
