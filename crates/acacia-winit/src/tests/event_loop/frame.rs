use super::*;

#[test]
fn secondary_window_clear_keeps_its_shade_on_a_surface_without_srgb() {
    let id = AcaciaWindowId(1);
    let linear = secondary_window_clear_color(id, TextureFormat::Bgra8UnormSrgb);
    let encoded = secondary_window_clear_color(id, TextureFormat::Bgra8Unorm);

    assert_eq!((linear.r, linear.g, linear.b), (0.05, 0.16, 0.32));
    // The sRGB encodings of 0.05, 0.16 and 0.32.
    for (channel, expected) in [
        (encoded.r, 0.247_801),
        (encoded.g, 0.436_627),
        (encoded.b, 0.601_243),
    ] {
        assert!((channel - expected).abs() < 1e-5, "{channel} != {expected}");
    }
    assert_eq!(encoded.a, 1.0);
}
