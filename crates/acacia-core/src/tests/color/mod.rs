use super::*;
use crate::engine::ToGlam;

#[test]
fn constants_match_expected_channels() {
    assert_eq!(Color::WHITE, Color::new(1.0, 1.0, 1.0, 1.0));
    assert_eq!(Color::BLACK, Color::new(0.0, 0.0, 0.0, 1.0));
    assert_eq!(Color::RED, Color::new(1.0, 0.0, 0.0, 1.0));
    assert_eq!(Color::GREEN, Color::new(0.0, 1.0, 0.0, 1.0));
    assert_eq!(Color::BLUE, Color::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(Color::YELLOW, Color::new(1.0, 1.0, 0.0, 1.0));
    assert_eq!(Color::CYAN, Color::new(0.0, 1.0, 1.0, 1.0));
    assert_eq!(Color::MAGENTA, Color::new(1.0, 0.0, 1.0, 1.0));
    assert_eq!(Color::CLEAR, Color::new(0.0, 0.0, 0.0, 0.0));
    assert_eq!(Color::default(), Color::CLEAR);
    assert_eq!(Color32::default(), Color32::new(0, 0, 0, 0));
}

#[test]
fn white_and_black_and_primaries_are_exact() {
    assert_eq!(Color::WHITE.to_linear(), Vector4::new(1.0, 1.0, 1.0, 1.0));
    assert_eq!(Color::from_linear(Vector4::new(1.0, 1.0, 1.0, 1.0)), Color::WHITE);

    assert_eq!(Color::BLACK.to_linear(), Vector4::new(0.0, 0.0, 0.0, 1.0));
    assert_eq!(Color::from_linear(Vector4::new(0.0, 0.0, 0.0, 1.0)), Color::BLACK);

    assert_eq!(Color::CLEAR.to_linear(), Vector4::ZERO);
    assert_eq!(Color::from_linear(Vector4::ZERO), Color::CLEAR);

    assert_eq!(Color::RED.to_linear(), Vector4::new(1.0, 0.0, 0.0, 1.0));
    assert_eq!(Color::from_linear(Vector4::new(1.0, 0.0, 0.0, 1.0)), Color::RED);
}

#[test]
fn srgb_linear_round_trip_preserves_channels_and_alpha() {
    let samples = [
        Color::new(0.0, 0.02, 0.04045, 0.125),
        Color::new(0.04046, 0.2, 0.4, 0.5),
        Color::new(0.5, 0.6, 0.8, 0.75),
        Color::new(0.9, 0.99, 1.0, 0.9375),
    ];

    for color in samples {
        let linear = color.to_linear();
        assert_eq!(linear.w, color.a);
        let round_tripped = Color::from_linear(linear);
        assert!(
            (round_tripped.r - color.r).abs() <= 1e-6,
            "r: {round_tripped:?} vs {color:?}"
        );
        assert!(
            (round_tripped.g - color.g).abs() <= 1e-6,
            "g: {round_tripped:?} vs {color:?}"
        );
        assert!(
            (round_tripped.b - color.b).abs() <= 1e-6,
            "b: {round_tripped:?} vs {color:?}"
        );
        assert_eq!(round_tripped.a, color.a);
    }
}

#[test]
fn linear_midpoint_matches_iec_61966_2_1_transfer() {
    // Linear 0.5 encodes to sRGB ~0.735357, matching the C# LinearColor tests.
    let mid = Color::from_linear(Vector4::splat(0.5));
    assert!((mid.r - 0.735_356_9).abs() <= 1e-6);
    assert!((mid.g - 0.735_356_9).abs() <= 1e-6);
    assert!((mid.b - 0.735_356_9).abs() <= 1e-6);
    assert_eq!(mid.a, 0.5);

    // Linear segment below 0.0031308 / 0.04045 uses exact 12.92 scale.
    let dark = Color::new(0.01292, 0.02584, 0.03876, 0.375);
    let linear = dark.to_linear();
    assert!((linear.x - 0.001).abs() <= 1e-7);
    assert!((linear.y - 0.002).abs() <= 1e-7);
    assert!((linear.z - 0.003).abs() <= 1e-7);
    assert_eq!(linear.w, 0.375);
}

#[test]
fn from_linear_clamps_out_of_range_channels_and_passes_alpha_linearly() {
    let clamped = Color::from_linear(Vector4::new(-0.25, 1.5, f32::NEG_INFINITY, 2.0));
    assert_eq!(clamped, Color::new(0.0, 1.0, 0.0, 1.0));

    let neg_alpha = Color::from_linear(Vector4::new(f32::INFINITY, -10.0, 0.0, -0.5));
    assert_eq!(neg_alpha, Color::new(1.0, 0.0, 0.0, 0.0));

    let not_a_number = Color::from_linear(Vector4::new(f32::NAN, 1.0, 0.0, f32::NAN));
    assert_eq!(not_a_number, Color::new(0.0, 1.0, 0.0, 0.0));

    let passthrough = Color::new(0.25, 0.5, 0.75, 0.35);
    assert_eq!(passthrough.to_linear().w, 0.35);
}

#[test]
fn color32_supports_hash_and_eq() {
    let a = Color32::new(10, 20, 30, 255);
    let b = Color32::new(10, 20, 30, 255);
    let c = Color32::new(10, 20, 31, 255);
    assert_eq!(a, b);
    assert_ne!(a, c);

    let mut set = hashbrown::HashSet::new();
    set.insert(a);
    assert!(set.contains(&b));
    assert!(!set.contains(&c));
}

#[test]
fn color_matches_c_abi_layout() {
    assert_eq!(core::mem::size_of::<Color>(), 16);
    assert_eq!(core::mem::align_of::<Color>(), 4);
    assert_eq!(core::mem::offset_of!(Color, r), 0);
    assert_eq!(core::mem::offset_of!(Color, g), 4);
    assert_eq!(core::mem::offset_of!(Color, b), 8);
    assert_eq!(core::mem::offset_of!(Color, a), 12);
}

#[test]
fn signed_srgb_transfer_round_trips_wide_values() {
    for value in [
        -1.5_f64, -0.5, -0.04045, -0.01, 0.0, 0.01, 0.04045, 0.25, 0.5, 1.0, 1.75,
    ] {
        let encoded = linear_to_srgb_f64(value);
        let back = srgb_to_linear_f64(encoded);
        assert!((back - value).abs() <= 1e-12, "f64 {value} -> {encoded} -> {back}");
        let encoded_f32 = linear_to_srgb(value as f32);
        let back_f32 = srgb_to_linear(encoded_f32);
        assert!(
            (back_f32 - value as f32).abs() <= 1e-5,
            "f32 {value} -> {encoded_f32} -> {back_f32}"
        );
    }
    assert_eq!(srgb_to_linear_f64(0.0), 0.0);
    assert_eq!(linear_to_srgb_f64(0.0), 0.0);
    assert!(srgb_to_linear(-0.5) < 0.0);
    assert!(linear_to_srgb(-0.5) < 0.0);
}

#[test]
fn oklab_round_trips_srgb_primaries_and_gray() {
    for (r, g, b) in [
        (0.0_f32, 0.0, 0.0),
        (1.0, 1.0, 1.0),
        (1.0, 0.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.0, 0.0, 1.0),
        (0.25, 0.5, 0.75),
    ] {
        let [l, a, bk] = srgb_to_oklab(r, g, b);
        let lin = oklab_to_linear_srgb(l, a, bk);
        let back = [linear_to_srgb(lin[0]), linear_to_srgb(lin[1]), linear_to_srgb(lin[2])];
        assert!(
            (back[0] - r).abs() <= 1e-4 && (back[1] - g).abs() <= 1e-4 && (back[2] - b).abs() <= 1e-4,
            "({r}, {g}, {b}) -> ({l}, {a}, {bk}) -> {back:?}"
        );
    }
    let white = linear_srgb_to_oklab(1.0, 1.0, 1.0);
    assert!((white[0] - 1.0).abs() <= 1e-5 && white[1].abs() <= 1e-5 && white[2].abs() <= 1e-5);
}

#[test]
fn lerp_clamps_its_factor_and_interpolates_every_channel() {
    let from = Color::new(0.0, 0.5, 1.0, 0.0);
    let to = Color::new(1.0, 0.5, 0.0, 1.0);
    assert_eq!(Color::lerp(from, to, 0.25), Color::new(0.25, 0.5, 0.75, 0.25));
    assert_eq!(Color::lerp(from, to, -2.0), from);
    assert_eq!(Color::lerp(from, to, 3.0), to);
}

#[test]
fn hsv_converts_primaries_secondaries_and_grays() {
    let cases = [
        (Color::RED, Vector3::new(0.0, 1.0, 1.0)),
        (Color::YELLOW, Vector3::new(1.0 / 6.0, 1.0, 1.0)),
        (Color::GREEN, Vector3::new(2.0 / 6.0, 1.0, 1.0)),
        (Color::CYAN, Vector3::new(3.0 / 6.0, 1.0, 1.0)),
        (Color::BLUE, Vector3::new(4.0 / 6.0, 1.0, 1.0)),
        (Color::MAGENTA, Vector3::new(5.0 / 6.0, 1.0, 1.0)),
        (Color::new(0.5, 0.5, 0.5, 1.0), Vector3::new(0.0, 0.0, 0.5)),
        (Color::BLACK, Vector3::ZERO),
    ];
    for (color, hsv) in cases {
        assert!(
            color.to_hsv().to_glam().abs_diff_eq(hsv.to_glam(), 1e-6),
            "{color:?} -> {:?}",
            color.to_hsv()
        );
        let back = Color::from_hsv(hsv.x, hsv.y, hsv.z);
        assert!(
            (back.r - color.r).abs() < 1e-6 && (back.g - color.g).abs() < 1e-6 && (back.b - color.b).abs() < 1e-6,
            "{hsv:?} -> {back:?}"
        );
        assert_eq!(back.a, 1.0);
    }
}

#[test]
fn hsv_round_trips_mixed_colors_and_wraps_hue() {
    let color = Color::new(0.2, 0.7, 0.4, 1.0);
    let hsv = color.to_hsv();
    assert!((hsv.x - 0.4).abs() < 1e-6 && (hsv.y - 0.5 / 0.7).abs() < 1e-6 && hsv.z == 0.7);
    let back = Color::from_hsv(hsv.x, hsv.y, hsv.z);
    assert!((back.r - 0.2).abs() < 1e-6 && (back.g - 0.7).abs() < 1e-6 && (back.b - 0.4).abs() < 1e-6);
    let reddish = Color::new(0.8, 0.1, 0.3, 1.0).to_hsv();
    assert!(reddish.x > 5.0 / 6.0 && reddish.x < 1.0);
    assert_eq!(Color::from_hsv(1.25, 1.0, 1.0), Color::from_hsv(0.25, 1.0, 1.0));
    assert_eq!(Color::from_hsv(-0.75, 1.0, 1.0), Color::from_hsv(0.25, 1.0, 1.0));
    assert_eq!(Color::from_hsv(0.0, 2.0, 3.0), Color::RED);
}

#[test]
fn color32_conversions_round_half_away_from_zero() {
    assert_eq!(
        Color::new(1.0, 0.5, 0.0, 0.2).to_color32(),
        Color32::new(255, 128, 0, 51)
    );
    assert_eq!(Color32::new(255, 51, 0, 102).to_color(), Color::new(1.0, 0.2, 0.0, 0.4));
    for byte in [0u8, 1, 127, 128, 200, 255] {
        let color = Color32::new(byte, byte, byte, byte);
        assert_eq!(color.to_color().to_color32(), color);
    }
}

#[test]
fn hex_parses_every_length_with_or_without_hash() {
    assert_eq!(Color32::from_hex("#ff8000"), Some(Color32::new(255, 128, 0, 255)));
    assert_eq!(Color32::from_hex("FF800040"), Some(Color32::new(255, 128, 0, 64)));
    assert_eq!(Color32::from_hex("#f80"), Some(Color32::new(255, 136, 0, 255)));
    assert_eq!(Color32::from_hex("f804"), Some(Color32::new(255, 136, 0, 68)));
    for bad in ["", "#", "#ff", "#ff800", "#ff8000400", "#gg8000", "ff 800", "#ff800é"] {
        assert_eq!(Color32::from_hex(bad), None, "{bad}");
    }
    assert_eq!(Color32::new(255, 128, 0, 64).to_hex(), "#FF800040");
    let color = Color32::new(1, 2, 254, 9);
    assert_eq!(Color32::from_hex(&color.to_hex()), Some(color));
}

#[test]
fn a_color_from_foreign_memory_is_checked_again() {
    let color = Color::new(0.25, 0.5, 0.75, 1.0);
    assert_eq!(crate::engine::checked_color(&color), Some(color));
    for bad in [
        Color { r: 1.5, ..color },
        Color { g: -0.25, ..color },
        Color { b: f32::NAN, ..color },
        Color {
            a: f32::INFINITY,
            ..color
        },
    ] {
        assert_eq!(crate::engine::checked_color(&bad), None, "{bad:?}");
    }
}
