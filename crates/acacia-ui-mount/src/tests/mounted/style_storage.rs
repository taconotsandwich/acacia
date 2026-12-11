use super::*;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ui_api::{UiLengthPercentage, UiPropertyId, UiPropertyValue, UiPropertyValueData};

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn pixels(value: f32) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(value)))
}

#[test]
fn reservations_are_inert_and_bound_to_one_live_element() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut state = MountedUiInstance::new(document.clone(), None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    let property = longhand("opacity");
    let first = state.reserve_style(panel, property).unwrap();
    let second = state.reserve_style(panel, property).unwrap();
    assert!(state.view().presentation(index).is_empty());
    assert!(state.nodes.iter().all(|n| n.dirty.is_empty()));
    assert!(state.style_reservation_is_current(panel, property, &first));
    assert!(state.style_reservation_is_current(panel, property, &second));
    let other = MountedUiInstance::new(document, None);
    assert!(!other.style_reservation_is_current(panel, property, &first));
    let stale = UiElementId::new(panel.slot, panel.generation + 1);
    assert!(matches!(
        state.reserve_style(stale, property),
        Err(UiHandleRefusal::Stale)
    ));
    assert!(matches!(
        state.reserve_style(panel, UiPropertyId::new(u32::MAX)),
        Err(UiHandleRefusal::NotALonghand)
    ));
}

#[test]
fn prepared_style_writes_clear_and_descendant_damage_allocate_nothing() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut state = MountedUiInstance::new(document, None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
    let label = state.resolve(state.element_handle("label").unwrap()).unwrap();
    let opacity = longhand("opacity");
    let width = longhand("width");
    let _opacity_lease = state.reserve_style(panel, opacity).unwrap();
    let _width_lease = state.reserve_style(panel, width).unwrap();
    // A writer outside the animation arrives after admission. Its new property
    // must not consume the capacity held for either future animation child.
    state
        .live_node_mut(index)
        .unwrap()
        .write_style(longhand("height"), &pixels(20.), &[])
        .unwrap();
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    let original = state.capture_style(panel, opacity).unwrap();
    let (_, allocations) = allocations_during(|| {
        for i in 0..128 {
            state
                .write_style_now(panel, opacity, &number_value(f64::from(i) / 128.))
                .unwrap();
            state.write_style_now(panel, width, &pixels(i as f32)).unwrap();
            if i == 64 {
                state.live_node_mut(index).unwrap().clear_style(opacity).unwrap();
                state.restore_style(panel, &original).unwrap();
            }
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(state.style(index).opacity, 127. / 128.);
    assert_eq!(
        state.style(index).width,
        acacia_ui_style::LengthPercentageAuto::Px(127.)
    );
    assert!(state.nodes[label as usize].dirty.contains(DirtyFlags::STYLE_DIRTY));
    assert_eq!(state.view().presentation(index).len(), 3);
    assert!(state.view().presentation(index).iter().any(|d| matches!(
        d.parsed(),
        Some(acacia_ui_style::CssProperty::Width(
            acacia_ui_style::LengthPercentageAuto::Px(127.)
        ))
    )));
}

fn position(x: f32, y: f32) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Position2(acacia_ui_api::UiPosition2 {
        x: UiLengthPercentage::px(x),
        y: UiLengthPercentage::px(y),
    }))
}

#[test]
fn layer_list_writes_reuse_the_stored_override_and_allocate_nothing() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut state = MountedUiInstance::new(document, None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
    let property = longhand("background-position");
    let row = acacia_ui_style::descriptor(property).unwrap();
    let _lease = state.reserve_style(panel, property).unwrap();
    // The first write stores the one-layer list that every later write reuses.
    assert!(state.write_style_now(panel, property, &position(0., 0.)).unwrap());
    let (_, allocations) = allocations_during(|| {
        for i in 1..=128 {
            state
                .write_style_now(panel, property, &position(i as f32, 2. * i as f32))
                .unwrap();
        }
    });
    assert_eq!(allocations, 0);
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
fn restoration_preserves_override_presence_keywords_and_unrelated_values() {
    use acacia_ui_style::{CssProperty, LengthPercentageAuto};
    for overridden in [false, true] {
        let mut state = MountedUiInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
        let panel = state.element_handle("panel").unwrap();
        let index = state.resolve(panel).unwrap();
        let width = longhand("width");
        let _lease = state.reserve_style(panel, width).unwrap();
        if overridden {
            state.write_style_now(panel, width, &pixels(12.)).unwrap();
        }
        let before = state.capture_style(panel, width).unwrap();
        state.write_style_now(panel, width, &pixels(20.)).unwrap();
        state
            .write_style_now(panel, longhand("opacity"), &number_value(0.5))
            .unwrap();
        state.restore_style(panel, &before).unwrap();
        assert_eq!(
            state.style(index).width,
            if overridden {
                LengthPercentageAuto::Px(12.)
            } else {
                LengthPercentageAuto::Auto
            }
        );
        assert_eq!(state.style(index).opacity, 0.5);
        let after = state.capture_style(panel, width).unwrap();
        assert_eq!(after.presentation().is_some(), overridden);
        assert_eq!(after.computed(), before.computed());
        if !overridden {
            assert_eq!(after.computed(), &CssProperty::Width(LengthPercentageAuto::Auto));
        }
    }
}

#[test]
fn released_reservations_are_pruned_and_a_later_lease_is_distinct() {
    let mut state = MountedUiInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
    let property = longhand("opacity");
    let lease = state.reserve_style(panel, property).unwrap();
    let old = state.nodes[index as usize].presentation_reservations[0].1.clone();
    drop(lease);
    assert_eq!(old.strong_count(), 0);
    let next = state.reserve_style(panel, property).unwrap();
    assert_eq!(state.nodes[index as usize].presentation_reservations.len(), 1);
    assert!(!old.ptr_eq(&state.nodes[index as usize].presentation_reservations[0].1));
    assert!(state.style_reservation_is_current(panel, property, &next));
}

#[test]
fn immediate_material_writes_reserve_update_and_restore_without_leaking() {
    use acacia_value::Value;
    for overridden in [false, true] {
        let mut state = MountedUiInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
        let panel = state.element_handle("panel").unwrap();
        let index = state.resolve(panel).unwrap();
        let _lease = state.reserve_material_property(panel, "mix").unwrap();
        if overridden {
            state
                .write_material_property_now(panel, "mix", Value::Float(0.25))
                .unwrap();
        }
        let before = state.capture_material_property(panel, "mix").unwrap();
        assert!(
            state
                .write_material_property_now(panel, "mix", Value::Float(0.75))
                .unwrap()
        );
        assert_eq!(
            state.style(index).material_properties.get("mix"),
            Some(&Value::Float(0.75))
        );
        state.restore_material_property(panel, "mix", &before).unwrap();
        let expected = if overridden { Some(&Value::Float(0.25)) } else { None };
        assert_eq!(state.style(index).material_properties.get("mix"), expected);
        assert!(state.view().presentation(index).is_empty());
    }

    let mut state = MountedUiInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
    let panel = state.element_handle("panel").unwrap();
    let index = state.resolve(panel).unwrap();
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
