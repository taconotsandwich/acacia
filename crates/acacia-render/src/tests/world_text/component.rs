use super::*;

#[test]
fn authoring_round_trip_and_invalid_settings_share_component_validation() {
    let original = TextRenderer {
        text: "42\nReady".into(),
        color: Color::new(0.2, 0.3, 0.4, 0.5),
        max_width: 3.0,
        raster_mode: acacia_text::GlyphRasterMode::Pixel,
        ..Default::default()
    };
    let value = acacia_binary::to_value(&original).unwrap();
    let decoded: TextRenderer = acacia_binary::from_value(value).unwrap();
    assert_eq!(decoded, original);
    assert_eq!(TextRenderer::default().raster_mode(), acacia_text::GlyphRasterMode::Sdf);
    assert!(crate::engine::validate_text_renderer(&decoded).is_ok());
    assert!(
        crate::engine::validate_text_renderer(&TextRenderer {
            pixels_per_unit: 0.0,
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        crate::engine::validate_text_renderer(&TextRenderer {
            font_size: f32::NAN,
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        crate::engine::validate_text_renderer(&TextRenderer {
            max_width: -1.0,
            ..Default::default()
        })
        .is_err()
    );
}
