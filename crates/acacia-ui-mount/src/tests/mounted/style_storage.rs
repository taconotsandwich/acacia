use super::*;
use acacia_ui_api::{UiLengthPercentage, UiPropertyValue, UiPropertyValueData};

fn position(x: f32, y: f32) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Position2(acacia_ui_api::UiPosition2 {
        x: UiLengthPercentage::px(x),
        y: UiLengthPercentage::px(y),
    }))
}

#[test]
fn layer_list_writes_reuse_the_stored_override_and_reject_wrong_kind() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut state = MountedUiInstance::new(document, None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
    let property = longhand("background-position");
    let row = acacia_ui_style::descriptor(property).unwrap();
    assert!(state.write_style_now(panel, property, &position(0., 0.)).unwrap());
    assert!(state.write_style_now(panel, property, &position(128., 256.)).unwrap());
    let last = row.declaration_from_value(&position(128., 256.), &[]).unwrap();
    assert_eq!(row.computed_declaration(state.style(index)), Some(last.clone()));
    assert_eq!(state.view().presentation(index).len(), 1);
    assert_eq!(state.view().presentation(index)[0].parsed(), Some(&last));

    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    assert!(!state.write_style_now(panel, property, &position(128., 256.)).unwrap());
    assert!(state.nodes[index as usize].dirty.is_empty());
    assert!(state.write_style_now(panel, property, &position(1., 1.)).unwrap());
    assert!(state.nodes[index as usize].dirty.contains(DirtyFlags::STYLE_DIRTY));
    assert!(state.nodes[index as usize].dirty.contains(DirtyFlags::PAINT_DIRTY));

    let refused = state.write_style_now(panel, property, &number_value(1.));
    assert!(matches!(refused, Err(UiHandleRefusal::UnsupportedValue)));
    let kept = row.declaration_from_value(&position(1., 1.), &[]).unwrap();
    assert_eq!(state.view().presentation(index)[0].parsed(), Some(&kept));
}

#[test]
fn material_property_writes_and_clears_update_override_storage() {
    use acacia_value::Value;

    let mut state = MountedUiInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
    assert!(
        state
            .write_material_property_now(panel, "mix", Value::Float(0.75))
            .unwrap()
    );
    assert_eq!(
        state.style(index).material_properties.get("mix"),
        Some(&Value::Float(0.75))
    );
    assert!(
        state
            .live_node_mut(index)
            .unwrap()
            .write_material_property("tint", Value::Vec4(glam::Vec4::ONE))
            .unwrap()
    );
    assert!(
        state
            .live_node_mut(index)
            .unwrap()
            .clear_material_property("tint")
            .unwrap()
    );
    assert!(state.view().presentation(index).is_empty());
}
