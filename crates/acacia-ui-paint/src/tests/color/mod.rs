use super::*;

#[test]
fn authored_rgb_decodes_without_changing_coverage() {
    let decoded = srgb_to_linear([16.0 / 255.0, 0.5, 1.0, 0.25]);
    assert!((decoded[0] - 0.0051815).abs() < 0.000001);
    assert!((decoded[1] - 0.214041).abs() < 0.000001);
    assert_eq!(decoded[2..], [1.0, 0.25]);
    assert_eq!(srgb_to_linear([0.0, 0.04045, 0.0, 0.0])[3], 0.0);
    for byte in 0..=255 {
        let color = [byte as f32 / 255.0; 4];
        let stored = linear_to_srgb(srgb_to_linear(color));
        assert_eq!((stored[0] * 255.0).round() as u8, byte);
        assert_eq!(stored[3], color[3]);
    }
}
