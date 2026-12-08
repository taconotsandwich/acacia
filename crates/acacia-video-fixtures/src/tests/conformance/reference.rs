use super::*;

#[test]
fn rle_roundtrip_preserves_minimum_run_length_three() {
    let residuals = [7u8, 7, 7, 1, 2, 7, 7, 7];
    let encoded = rle_encode(&residuals).expect("encode residuals");
    assert_eq!(encoded[0], 0x80);
    assert_eq!(
        rle_decode(&encoded, residuals.len()).expect("decode residuals"),
        residuals
    );
}
