use std::sync::{Arc, LazyLock, Mutex};

use acacia_core::{ClockId, Color, Entity};
use acacia_ecs::World;
use acacia_ui_api::motion::{UiAnimTarget, UiKeyframeTrackInput, UiMotionHost, UiMotionPort, UiTransitionCandidate};
use acacia_ui_api::{UiBindingId, UiCollectionFieldId, UiCollectionId, UiCommandError, UiElementId};
use acacia_ui_core::compiled::collection::CompiledListLayout;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{LengthPercentage, LengthPercentageAuto};

use crate::mounted::{MountedUiInstance, UiCollectionRecord, UiDocumentStore, UiSelectionKey};
use crate::systems::layout::ui_layout_system;
use crate::systems::popup::ui_popup_state_system;
use crate::systems::style::ui_style_resolution_system;
use crate::systems::text::ui_text_shaping_system;
use crate::systems::ui_frame_context_system;
use crate::test_support::systems::{canvas, input_canvas, node_index};
use crate::test_support::{Work, take};
use crate::{
    UiBindingValue, UiBindingWrite, apply_presentation_bindings, replace_presentation_collection,
    set_presentation_binding, snapshot,
};

fn items_id() -> UiCollectionId {
    UiCollectionId::from_name("items")
}

fn key(id: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(id)
}

fn state_mut(world: &mut World, entity: Entity) -> &mut MountedUiInstance {
    world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap()
}

fn settle(world: &mut World) {
    ui_frame_context_system(world);
    ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}

#[test]
fn independent_rows_equal_writes_and_restyle_locality() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 400px; height: 200px; }",
        ".row { height: 20px; }",
        ".indent { margin-left: calc(var(--depth, 0) * 12px); }",
        ".bystander { width: 10px; }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" ",
        "style=\"--depth: 0\" acacia-bind-style=\"--depth: $item.depth\">",
        "<div id=\"indent\" class=\"indent\"></div>",
        "<div id=\"bystander\" class=\"bystander\"></div>",
        "</div></template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let depth = UiCollectionFieldId::from_name("depth");
    let rec = |id: i64, d: f64| UiCollectionRecord::new(key(id), vec![(depth, UiBindingValue::number(d))]);

    let (mut world, entity) = input_canvas(markup, 400, 200);
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, 1.0), rec(2, 3.0)],
    )
    .unwrap();
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let row_slot = |w: &World, id: i64, local: &str| {
        let s = canvas(w, entity);
        let h = s.collection_item_handle(list_id, &key(id), local).unwrap();
        s.resolve(h).unwrap()
    };
    let r1 = row_slot(&world, 1, "row");
    let r1_indent = row_slot(&world, 1, "indent");
    let r1_bystander = row_slot(&world, 1, "bystander");
    let r2 = row_slot(&world, 2, "row");
    let r2_indent = row_slot(&world, 2, "indent");

    assert_eq!(
        canvas(&world, entity).style(r1_indent).margin.left,
        LengthPercentageAuto::Px(12.0)
    );
    assert_eq!(
        canvas(&world, entity).style(r2_indent).margin.left,
        LengthPercentageAuto::Px(36.0)
    );

    // Equal writes trigger zero style resolves.
    take();
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, 1.0), rec(2, 3.0)],
    )
    .unwrap();
    settle(&mut world);
    let styled: Vec<u32> = take()
        .into_iter()
        .filter_map(|w| match w {
            Work::Style(idx) => Some(idx),
            _ => None,
        })
        .collect();
    assert!(styled.is_empty(), "equal writes must cause no restyle: {styled:?}");

    // Changing only row 1 restyles row 1 and its reader, not bystander or row 2.
    take();
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, 4.0), rec(2, 3.0)],
    )
    .unwrap();
    settle(&mut world);
    let styled: Vec<u32> = take()
        .into_iter()
        .filter_map(|w| match w {
            Work::Style(idx) => Some(idx),
            _ => None,
        })
        .collect();
    assert!(styled.contains(&r1), "row 1 must restyle");
    assert!(styled.contains(&r1_indent), "row 1 reader must restyle");
    assert!(!styled.contains(&r1_bystander), "row 1 bystander must not restyle");
    assert!(!styled.contains(&r2), "row 2 must not restyle");
    assert!(!styled.contains(&r2_indent), "row 2 reader must not restyle");
    assert_eq!(
        canvas(&world, entity).style(r1_indent).margin.left,
        LengthPercentageAuto::Px(48.0)
    );
    assert_eq!(
        canvas(&world, entity).style(r2_indent).margin.left,
        LengthPercentageAuto::Px(36.0)
    );

    // Typed Presentation override outranks inline-custom-property-fed longhand.
    let margin_left = acacia_ui_style::longhand_id("margin-left").unwrap();
    let px = crate::UiPropertyValue::new(crate::UiPropertyValueData::LengthPercentage(
        acacia_ui_api::UiLengthPercentage {
            value: 99.0,
            unit: acacia_ui_api::UiLengthPercentageUnit::Px,
        },
    ));
    state_mut(&mut world, entity)
        .live_node_mut(r1_indent)
        .unwrap()
        .write_style(margin_left, &px, &[])
        .unwrap();
    settle(&mut world);
    assert_eq!(
        canvas(&world, entity).style(r1_indent).margin.left,
        LengthPercentageAuto::Px(99.0)
    );
}

#[test]
fn invalid_writes_are_atomic_for_slots_and_collections() {
    let markup = concat!(
        "<html><head><style>",
        ".bar { height: calc(var(--bar-height, 0) * 1px); }",
        ".row { width: calc(var(--w, 0) * 1px); }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" ",
        "style=\"--w: 10\" acacia-bind-style=\"--w: $item.w\"></div>",
        "</template></head><body>",
        "<div id=\"a\" class=\"bar\" style=\"--bar-height: 5\" acacia-bind-style=\"--bar-height: a\"></div>",
        "<div id=\"b\" class=\"bar\" style=\"--bar-height: 5\" acacia-bind-style=\"--bar-height: b\"></div>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let a = UiBindingId::from_name("a");
    let b = UiBindingId::from_name("b");
    let w_field = UiCollectionFieldId::from_name("w");
    let rec = |id: i64, val: UiBindingValue| UiCollectionRecord::new(key(id), vec![(w_field, val)]);

    set_presentation_binding(state_mut(&mut world, entity), a, UiBindingValue::number(10.0)).unwrap();
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, UiBindingValue::number(20.0))],
    )
    .unwrap();
    settle(&mut world);

    // Atomic slot batch: valid write to `a` paired with NaN/text write to `b` rejects the whole batch.
    for bad in [
        UiBindingValue::number(f64::NAN),
        UiBindingValue::number(f64::INFINITY),
        UiBindingValue::text("10".to_owned()),
    ] {
        let err = apply_presentation_bindings(
            state_mut(&mut world, entity),
            &[
                UiBindingWrite {
                    binding: a,
                    value: UiBindingValue::number(99.0),
                },
                UiBindingWrite { binding: b, value: bad },
            ],
        )
        .unwrap_err();
        assert_eq!(err, UiCommandError::TransactionRejected);
        let a_node = node_index(&world, entity, "#a");
        assert!(
            !canvas(&world, entity)
                .view()
                .live_node(a_node)
                .unwrap()
                .state()
                .dirty
                .contains(DirtyFlags::STYLE_DIRTY)
        );
        assert_eq!(
            canvas(&world, entity).style(a_node).height,
            LengthPercentageAuto::Px(10.0)
        );
    }

    // Atomic collection write: missing field, text value, or non-finite number leaves prior rows intact.
    for bad_records in [
        vec![
            rec(1, UiBindingValue::number(50.0)),
            UiCollectionRecord::new(key(2), vec![]),
        ],
        vec![
            rec(1, UiBindingValue::number(50.0)),
            rec(2, UiBindingValue::text("50".to_owned())),
        ],
        vec![
            rec(1, UiBindingValue::number(50.0)),
            rec(2, UiBindingValue::number(f64::NAN)),
        ],
    ] {
        assert!(replace_presentation_collection(state_mut(&mut world, entity), items_id(), bad_records).is_err());
        let list_id = canvas(&world, entity).element_handle("list").unwrap();
        let row1 = canvas(&world, entity)
            .resolve(
                canvas(&world, entity)
                    .collection_item_handle(list_id, &key(1), "row")
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(canvas(&world, entity).style(row1).width, LengthPercentageAuto::Px(20.0));
    }
}

#[test]
fn released_rebound_and_snapshot_restored_rows_rebuild_inline_custom_properties() {
    let markup = concat!(
        "<html><head><style>",
        ".slot-box { height: calc(var(--h, 0) * 1px); }",
        ".row { width: calc(var(--w, 0) * 1px); }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" ",
        "style=\"--w: 5\" acacia-bind-style=\"--w: $item.w\"></div>",
        "</template></head><body>",
        "<div id=\"slot\" class=\"slot-box\" style=\"--h: 0\" acacia-bind-style=\"--h: h\"></div>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let h_slot = UiBindingId::from_name("h");
    let w_field = UiCollectionFieldId::from_name("w");
    let rec = |id: i64, w: f64| UiCollectionRecord::new(key(id), vec![(w_field, UiBindingValue::number(w))]);

    let (mut world, entity) = input_canvas(markup, 400, 200);
    set_presentation_binding(state_mut(&mut world, entity), h_slot, UiBindingValue::number(33.0)).unwrap();
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, 40.0), rec(2, 80.0)],
    )
    .unwrap();
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let row_slot = |w: &World, id: i64| {
        let s = canvas(w, entity);
        s.resolve(s.collection_item_handle(list_id, &key(id), "row").unwrap())
            .unwrap()
    };
    let s1 = row_slot(&world, 1);
    let s2 = row_slot(&world, 2);

    // Direct rebind: replace key 2 (80) with key 3 (5 == authored fallback).
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, 40.0), rec(3, 5.0)],
    )
    .unwrap();
    settle(&mut world);
    assert_eq!(row_slot(&world, 3), s2);
    assert_eq!(canvas(&world, entity).style(s2).width, LengthPercentageAuto::Px(5.0));

    // Release key 3 into pool, then grow with key 4 (64).
    replace_presentation_collection(state_mut(&mut world, entity), items_id(), vec![rec(1, 40.0)]).unwrap();
    settle(&mut world);
    replace_presentation_collection(
        state_mut(&mut world, entity),
        items_id(),
        vec![rec(1, 40.0), rec(4, 64.0)],
    )
    .unwrap();
    settle(&mut world);
    assert_eq!(row_slot(&world, 4), s2);
    assert_eq!(canvas(&world, entity).style(s2).width, LengthPercentageAuto::Px(64.0));
    assert_eq!(canvas(&world, entity).style(s1).width, LengthPercentageAuto::Px(40.0));

    // Snapshot capture and restore rebuilds both slot and collection inline custom properties.
    let bytes = snapshot::capture(&canvas(&world, entity)).unwrap();
    let mut restored = MountedUiInstance::new(Arc::new(crate::test_support::document(markup)), None);
    snapshot::restore(&mut restored, &bytes).unwrap();
    crate::systems::style::settle_pending_styles(&mut restored);
    let restored_slot = restored.dom().query_selector("#slot").unwrap();
    assert_eq!(restored.style(restored_slot).height, LengthPercentageAuto::Px(33.0));
    let restored_list = restored.element_handle("list").unwrap();
    let restored_r1 = restored
        .resolve(restored.collection_item_handle(restored_list, &key(1), "row").unwrap())
        .unwrap();
    let restored_r4 = restored
        .resolve(restored.collection_item_handle(restored_list, &key(4), "row").unwrap())
        .unwrap();
    assert_eq!(restored.style(restored_r1).width, LengthPercentageAuto::Px(40.0));
    assert_eq!(restored.style(restored_r4).width, LengthPercentageAuto::Px(64.0));
}

#[test]
fn style_attribute_selector_reach_restyles_ancestors_descendants_and_siblings() {
    let markup = concat!(
        "<html><head><style>",
        ".wrap { background-color: #000000; }",
        ".wrap:has(.row[style*=\"--depth: 2\"]) { background-color: #ff0000; }",
        ".row { color: #000000; }",
        ".row[style*=\"--depth: 2\"] { color: #00ff00; }",
        ".row[style*=\"--depth: 2\"] .badge { width: 24px; }",
        ".row[style*=\"--depth: 2\"] ~ .tip { padding-left: 34px; }",
        "</style></head><body>",
        "<div id=\"wrap\" class=\"wrap\">",
        "<div id=\"row\" class=\"row\" style=\"height: 20px; --depth: 0\" acacia-bind-style=\"--depth: depth\">",
        "<div id=\"badge\" class=\"badge\"></div>",
        "</div>",
        "<div id=\"tip\" class=\"tip\"></div>",
        "</div></body></html>",
    );
    let depth = UiBindingId::from_name("depth");
    let (mut world, entity) = input_canvas(markup, 400, 200);
    settle(&mut world);

    let wrap = node_index(&world, entity, "#wrap");
    let row = node_index(&world, entity, "#row");
    let badge = node_index(&world, entity, "#badge");
    let tip = node_index(&world, entity, "#tip");
    assert_eq!(canvas(&world, entity).style(wrap).background_color, Color::BLACK);
    assert_eq!(canvas(&world, entity).style(badge).width, LengthPercentageAuto::Auto);
    assert_eq!(
        canvas(&world, entity).style(tip).padding.left,
        LengthPercentage::Px(0.0)
    );

    set_presentation_binding(state_mut(&mut world, entity), depth, UiBindingValue::number(2.0)).unwrap();
    settle(&mut world);
    assert_eq!(
        canvas(&world, entity).style(wrap).background_color,
        Color::new(1.0, 0.0, 0.0, 1.0)
    );
    assert_eq!(canvas(&world, entity).style(row).color, Color::new(0.0, 1.0, 0.0, 1.0));
    assert_eq!(
        canvas(&world, entity).style(badge).width,
        LengthPercentageAuto::Px(24.0)
    );
    assert_eq!(
        canvas(&world, entity).style(tip).padding.left,
        LengthPercentage::Px(34.0)
    );

    // Flipping away from 2 reverts all four readers.
    set_presentation_binding(state_mut(&mut world, entity), depth, UiBindingValue::number(1.0)).unwrap();
    settle(&mut world);
    assert_eq!(canvas(&world, entity).style(wrap).background_color, Color::BLACK);
    assert_eq!(canvas(&world, entity).style(row).color, Color::BLACK);
    assert_eq!(canvas(&world, entity).style(badge).width, LengthPercentageAuto::Auto);
    assert_eq!(
        canvas(&world, entity).style(tip).padding.left,
        LengthPercentage::Px(0.0)
    );
}

#[test]
fn tooltip_reader_restyles_when_bound_custom_property_changes() {
    let markup = concat!(
        "<html><head><style>",
        "div::-acacia-tooltip { padding-left: calc(10px + var(--depth, 0) * 12px); }",
        "span::-acacia-tooltip { padding-left: calc(4px + var(--depth, 0) * 10px); }",
        "</style></head><body>",
        "<div id=\"row\" title=\"Row tip\" style=\"--depth: 0\" acacia-bind-style=\"--depth: depth\">",
        "<span id=\"child\" title=\"Child tip\"></span>",
        "</div></body></html>",
    );
    let depth = UiBindingId::from_name("depth");
    let (mut world, entity) = input_canvas(markup, 400, 200);
    settle(&mut world);

    let row = node_index(&world, entity, "#row");
    let child = node_index(&world, entity, "#child");
    let row_tip = canvas(&world, entity)
        .view()
        .live_node(row)
        .unwrap()
        .state()
        .tooltip_node
        .unwrap();
    let child_tip = canvas(&world, entity)
        .view()
        .live_node(child)
        .unwrap()
        .state()
        .tooltip_node
        .unwrap();
    assert_eq!(
        canvas(&world, entity).style(row_tip).padding.left,
        LengthPercentage::Px(10.0)
    );
    assert_eq!(
        canvas(&world, entity).style(child_tip).padding.left,
        LengthPercentage::Px(4.0)
    );

    set_presentation_binding(state_mut(&mut world, entity), depth, UiBindingValue::number(3.0)).unwrap();
    settle(&mut world);
    assert_eq!(
        canvas(&world, entity).style(row_tip).padding.left,
        LengthPercentage::Px(46.0)
    );
    assert_eq!(
        canvas(&world, entity).style(child_tip).padding.left,
        LengthPercentage::Px(34.0)
    );
}

#[test]
fn virtual_row_uses_variable_measurement_when_row_size_reads_bound_property() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 300px; height: 200px; }",
        "#var-list, #fix-list { width: 300px; height: 200px; }",
        ".var-row { height: calc(var(--row-h, 24) * 1px); }",
        ".fix-row { height: 20px; }",
        ".fix-indent { margin-left: calc(var(--depth, 0) * 12px); }",
        "</style>",
        "<template name=\"var-row\">",
        "<div id=\"row\" class=\"var-row\" acacia-item-key=\"$key\" ",
        "style=\"--row-h: 24\" acacia-bind-style=\"--row-h: $item.h\"></div>",
        "</template>",
        "<template name=\"fix-row\">",
        "<div id=\"row\" class=\"fix-row\" acacia-item-key=\"$key\" ",
        "style=\"height: 20px; --depth: 0\" acacia-bind-style=\"--depth: $item.depth\">",
        "<div class=\"fix-indent\"></div></div>",
        "</template>",
        "</head><body>",
        "<acacia-list-view id=\"var-list\" acacia-items=\"var_items\" ",
        "acacia-item-template=\"var-row\"></acacia-list-view>",
        "<acacia-list-view id=\"fix-list\" acacia-items=\"fix_items\" ",
        "acacia-item-template=\"fix-row\"></acacia-list-view>",
        "</body></html>",
    );
    let var_items = UiCollectionId::from_name("var_items");
    let h_field = UiCollectionFieldId::from_name("h");
    let rec = |id: i64, h: f64| UiCollectionRecord::new(key(id), vec![(h_field, UiBindingValue::number(h))]);

    let (mut world, entity) = input_canvas(markup, 300, 400);
    settle(&mut world);

    let var_list = node_index(&world, entity, "#var-list");
    let fix_list = node_index(&world, entity, "#fix-list");
    assert!(matches!(
        canvas(&world, entity).virtual_list_layout(0, var_list),
        Some(CompiledListLayout::Variable { .. })
    ));
    assert_eq!(
        canvas(&world, entity).virtual_list_layout(1, fix_list),
        Some(CompiledListLayout::Fixed {
            height: 20.0,
            overscan: 2
        })
    );

    replace_presentation_collection(
        state_mut(&mut world, entity),
        var_items,
        vec![rec(1, 20.0), rec(2, 60.0), rec(3, 40.0)],
    )
    .unwrap();
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle("var-list").unwrap();
    let rect_of = |id: i64| {
        let s = canvas(&world, entity);
        let slot = s
            .resolve(s.collection_item_handle(list_id, &key(id), "row").unwrap())
            .unwrap();
        s.layout_rect(slot).unwrap()
    };
    let r1 = rect_of(1);
    let r2 = rect_of(2);
    let r3 = rect_of(3);
    assert_eq!((r1.y, r1.height), (0.0, 20.0));
    assert_eq!((r2.y, r2.height), (20.0, 60.0));
    assert_eq!((r3.y, r3.height), (80.0, 40.0));
    assert_eq!(
        canvas(&world, entity)
            .view()
            .live_node(var_list)
            .unwrap()
            .state()
            .virtual_extent,
        Some(120.0)
    );
}

#[test]
fn transition_candidate_fires_only_after_first_projection_and_not_on_rebind_or_reuse() {
    static TRANSITIONS: LazyLock<Mutex<Vec<UiElementId>>> = LazyLock::new(|| Mutex::new(Vec::new()));
    struct MotionRecorder;
    static HOST: MotionRecorder = MotionRecorder;
    impl UiMotionHost for MotionRecorder {
        fn collect_canvas_transition_elements(&self, _world: &World, _canvas: Entity, _out: &mut Vec<UiElementId>) {}
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: ClockId,
            element: UiElementId,
            _reduced_motion: bool,
            _suppressed: &[UiAnimTarget],
            candidates: &[UiTransitionCandidate],
        ) {
            if !candidates.is_empty() {
                TRANSITIONS.lock().unwrap().push(element);
            }
        }
        fn reconcile_element_animations(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: ClockId,
            _element: UiElementId,
            _reduced_motion: bool,
            _tracks: &[UiKeyframeTrackInput],
        ) {
        }
        fn flush_restyled_elements(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: ClockId,
            _elements: &[UiElementId],
        ) {
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: Entity, _clock: ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: Entity, _element: UiElementId) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: Entity) -> bool {
            false
        }
        fn set_timeline_override(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _element: UiElementId,
            _target: &UiAnimTarget,
            _active: bool,
        ) {
        }
    }

    let markup = concat!(
        "<html><head><style>",
        ".bar { height: calc(var(--bar-height, 0) * 1px); transition: height 0.2s linear; }",
        "</style><template name=\"bar\">",
        "<div id=\"bar\" class=\"bar\" acacia-item-key=\"$key\" ",
        "style=\"--bar-height: 0\" acacia-bind-style=\"--bar-height: $item.height\"></div>",
        "</template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"bar\"></div>",
        "</body></html>",
    );
    let height = UiCollectionFieldId::from_name("height");
    let rec = |id: i64, h: f64| UiCollectionRecord::new(key(id), vec![(height, UiBindingValue::number(h))]);

    TRANSITIONS.lock().unwrap().clear();
    let (mut world, entity) = input_canvas(markup, 300, 200);
    world.insert_resource(UiMotionPort::new(&HOST));

    // First projection: no transition candidate.
    replace_presentation_collection(state_mut(&mut world, entity), items_id(), vec![rec(1, 20.0)]).unwrap();
    settle(&mut world);
    assert!(
        TRANSITIONS.lock().unwrap().is_empty(),
        "first projection must not produce transition candidates"
    );

    // Update surviving row: produces transition candidate.
    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let row1_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(1), "bar")
        .unwrap();
    TRANSITIONS.lock().unwrap().clear();
    replace_presentation_collection(state_mut(&mut world, entity), items_id(), vec![rec(1, 45.0)]).unwrap();
    settle(&mut world);
    assert!(
        TRANSITIONS.lock().unwrap().contains(&row1_id),
        "updating a live row must emit a transition candidate"
    );

    // Direct rebind in one reconcile (key 1 -> key 2): no transition candidate.
    TRANSITIONS.lock().unwrap().clear();
    replace_presentation_collection(state_mut(&mut world, entity), items_id(), vec![rec(2, 10.0)]).unwrap();
    settle(&mut world);
    assert!(
        TRANSITIONS.lock().unwrap().is_empty(),
        "rebound row must start at the new value with no transition"
    );

    // Park row 2 into pool, then grow with key 3: no transition candidate.
    replace_presentation_collection(state_mut(&mut world, entity), items_id(), vec![]).unwrap();
    settle(&mut world);
    TRANSITIONS.lock().unwrap().clear();
    replace_presentation_collection(state_mut(&mut world, entity), items_id(), vec![rec(3, 35.0)]).unwrap();
    settle(&mut world);
    assert!(
        TRANSITIONS.lock().unwrap().is_empty(),
        "reused pooled row must start at the new value with no transition"
    );
}
