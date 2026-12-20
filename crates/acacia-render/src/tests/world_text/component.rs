use super::*;

#[test]
fn authoring_round_trip_and_invalid_settings_share_component_validation() {
    let original = TextRenderer {
        text: "42\nReady".into(),
        color: Color::new(0.2, 0.3, 0.4, 0.5),
        max_width: 3.0,
        ..Default::default()
    };
    let value = acacia_binary::to_value(&original).unwrap();
    let decoded: TextRenderer = acacia_binary::from_value(value).unwrap();
    assert_eq!(decoded, original);
    assert!(decoded.validate().is_ok());
    assert!(
        TextRenderer {
            pixels_per_unit: 0.0,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TextRenderer {
            font_size: f32::NAN,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TextRenderer {
            max_width: -1.0,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}
