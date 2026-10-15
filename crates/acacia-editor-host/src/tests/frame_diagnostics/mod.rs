use super::*;

#[test]
fn encode_png_produces_a_valid_png_and_rejects_size_mismatch() {
    // 2x2 opaque red.
    let rgba = [255u8, 0, 0, 255].repeat(4);
    let png = encode_png(&rgba, 2, 2).unwrap();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    // A buffer that does not match the claimed dimensions is rejected, not a panic.
    assert!(encode_png(&rgba, 4, 4).is_err());
}
