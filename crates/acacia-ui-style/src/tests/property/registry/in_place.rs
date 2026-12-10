use super::*;
use crate::computed::ComputedStyle;
use acacia_ui_api::{UiLengthPercentage, UiPosition2, UiPropertyValueData};

fn position(x: f32, y: f32) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Position2(UiPosition2 {
        x: UiLengthPercentage::px(x),
        y: UiLengthPercentage::px(y),
    }))
}

fn layers(declaration: &CssProperty) -> *const crate::BackgroundPosition {
    match declaration {
        CssProperty::BackgroundPosition(layers) => layers.as_ptr(),
        other => panic!("not a background position: {other:?}"),
    }
}

#[test]
fn a_layer_list_is_written_over_its_own_storage() {
    let row = descriptor_by_name("background-position").unwrap();
    let mut declaration = row.parse_value("1px 2px, 3px 4px").unwrap();
    let storage = layers(&declaration);
    assert_eq!(
        row.write_value_into(&mut declaration, &position(5., 6.), &[]),
        Some(Ok(true))
    );
    assert_eq!(declaration, row.declaration_from_value(&position(5., 6.), &[]).unwrap());
    assert_eq!(layers(&declaration), storage);
    assert_eq!(
        row.write_value_into(&mut declaration, &position(5., 6.), &[]),
        Some(Ok(false))
    );
    let written = declaration.clone();
    let number = UiPropertyValue::new(UiPropertyValueData::Number(1.));
    assert_eq!(
        row.write_value_into(&mut declaration, &number, &[]),
        Some(Err(UiValueRefusal::WrongKind))
    );
    assert_eq!(declaration, written);
}

#[test]
fn a_payload_without_storage_or_of_another_longhand_is_rebuilt() {
    let opacity = descriptor_by_name("opacity").unwrap();
    let number = UiPropertyValue::new(UiPropertyValueData::Number(0.25));
    let mut declaration = CssProperty::Opacity(0.5);
    assert_eq!(opacity.write_value_into(&mut declaration, &number, &[]), None);
    assert_eq!(declaration, CssProperty::Opacity(0.5));
    let row = descriptor_by_name("background-position").unwrap();
    assert_eq!(row.write_value_into(&mut declaration, &position(1., 1.), &[]), None);
    assert_eq!(declaration, CssProperty::Opacity(0.5));
}

#[test]
fn applying_reports_a_change_and_keeps_the_field_storage() {
    let row = descriptor_by_name("background-position").unwrap();
    let mut style = ComputedStyle::default();
    let first = row.declaration_from_value(&position(1., 2.), &[]).unwrap();
    assert!(row.apply_changed(&mut style, &first));
    let storage = style.background_position.as_ptr();
    assert!(!row.apply_changed(&mut style, &first));
    let second = row.declaration_from_value(&position(3., 4.), &[]).unwrap();
    assert!(row.apply_changed(&mut style, &second));
    assert_eq!(style.background_position.as_ptr(), storage);
    assert_eq!(row.computed_declaration(&style), Some(second));
}
