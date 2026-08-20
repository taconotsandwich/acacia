use super::*;

#[test]
fn normal_alpha_composite_matches_current_integer_pipeline() {
    let mut destination = [0, 0, 255, 255];
    blend_pixel(&mut destination, [255, 0, 0, 128], 255, BlendMode::Normal);
    assert_eq!(destination, [128, 0, 127, 255]);
}

#[test]
fn multiply_matches_current_integer_channel_product() {
    let mut destination = [128, 64, 255, 255];
    blend_pixel(
        &mut destination,
        [128, 128, 128, 255],
        255,
        BlendMode::Multiply,
    );
    assert_eq!(destination, [64, 32, 128, 255]);
}

#[test]
fn nonlinear_blend_modes_match_current_boundary_rules() {
    assert_eq!(
        blend_rgb([0, 255, 0], [255, 0, 0], BlendMode::ColorDodge),
        [0, 255, 0]
    );
    assert_eq!(
        blend_rgb([255, 0, 255], [0, 255, 0], BlendMode::ColorBurn),
        [255, 0, 255]
    );
    assert_eq!(
        blend_rgb([0, 128, 255], [0, 255, 0], BlendMode::Divide),
        [0, 128, 255]
    );
}

#[test]
fn opacity_multiplication_uses_current_rounding() {
    assert_eq!(multiply_opacity(128, 128), 64);
    assert_eq!(multiply_opacity(255, 128), 128);
}
