use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::test_support::systems::with_canvas_mut;
use crate::{UICollectionId, UICollectionRecord, UISelectionKey};

#[test]
fn snapshot_restores_measured_offscreen_keys_before_resolving_their_state() {
    let (mut source_world, source_entity) = input_canvas(MARKUP, 300, 200);
    with_canvas_mut(&mut source_world, source_entity, |world, state| {
        crate::replace_presentation_collection(
            world,
            state,
            UICollectionId::from_name("rows"),
            (0..1000)
                .map(|key| UICollectionRecord::new(UISelectionKey::Integer(key), vec![]))
                .collect(),
        )
        .unwrap();
    });
    ui_style_resolution_system(&mut source_world);
    ui_layout_system(&mut source_world);
    let old = with_canvas_mut(&mut source_world, source_entity, |world, state| {
        let list = state.element_handle(world, "list").unwrap();
        let old = state
            .collection_item_handle(world, list, &UISelectionKey::Integer(0), "position")
            .unwrap();
        let list_entity = state.resolve(world, list).unwrap();
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, 1007.0]).unwrap();
        old
    });
    ui_layout_system(&mut source_world);
    let (bytes, key, offset, measured) = with_canvas_mut(&mut source_world, source_entity, |world, state| {
        assert!(state.resolve(world, old).is_err());
        let projection = state.collections.projection(0).unwrap();
        let key = projection.mounted[1].0.clone();
        let measured = projection.rows.heights.clone();
        let list = state.element_handle(world, "list").unwrap();
        let row = state.collection_item_handle(world, list, &key, "position").unwrap();
        state.write_text(world, row, "survives recycling").unwrap();
        state.focused_node = Some(state.resolve(world, row).unwrap());
        let list_entity = state.resolve(world, list).unwrap();
        let offset = world
            .get::<crate::components::UILayoutState>(list_entity)
            .unwrap()
            .scroll_offset();
        let bytes = crate::snapshot::capture(world, state).unwrap();
        (bytes, key, offset, measured)
    });
    let (mut target_world, target_entity) = input_canvas(MARKUP, 300, 200);
    with_canvas_mut(&mut target_world, target_entity, |world, state| {
        crate::snapshot::restore(world, state, &bytes).unwrap();
        let list = state.element_handle(world, "list").unwrap();
        let row = state.collection_item_handle(world, list, &key, "position").unwrap();
        assert_eq!(
            state.read_text(world, row).unwrap().as_deref(),
            Some("survives recycling")
        );
        assert_eq!(state.focused_node, Some(state.resolve(world, row).unwrap()));
        assert_eq!(state.collections.projection(0).unwrap().rows.heights, measured);
        let list_entity = state.resolve(world, list).unwrap();
        assert_eq!(
            world
                .get::<crate::components::UILayoutState>(list_entity)
                .unwrap()
                .scroll_offset(),
            offset
        );
    });
    ui_style_resolution_system(&mut target_world);
    ui_layout_system(&mut target_world);
    let store = target_world.resource::<UIDocumentStore>();
    let state = store.get(target_entity).unwrap();
    let list = state.element_handle(&target_world, "list").unwrap();
    let row = state
        .collection_item_handle(&target_world, list, &key, "position")
        .unwrap();
    assert_eq!(
        state.read_text(&target_world, row).unwrap().as_deref(),
        Some("survives recycling")
    );
    assert_eq!(state.focused_node, Some(state.resolve(&target_world, row).unwrap()));
}

#[test]
fn snapshot_preserves_offscreen_logical_focus_and_range_anchor_across_reorder() {
    let (mut source_world, source_entity) = input_canvas(MARKUP, 300, 200);
    with_canvas_mut(&mut source_world, source_entity, |world, state| {
        crate::replace_presentation_collection(
            world,
            state,
            UICollectionId::from_name("rows"),
            (0..1000)
                .map(|key| UICollectionRecord::new(UISelectionKey::Integer(key), vec![]))
                .collect(),
        )
        .unwrap();
    });
    ui_style_resolution_system(&mut source_world);
    ui_layout_system(&mut source_world);
    with_canvas_mut(&mut source_world, source_entity, |world, state| {
        let list = state.element_handle(world, "list").unwrap();
        let row = state
            .collection_item_handle(world, list, &UISelectionKey::Integer(0), "position")
            .unwrap();
        let row_entity = state.resolve(world, row).unwrap();
        crate::systems::focus::seat_focus(world, state, Some(row_entity), crate::UIFocusModality::Keyboard);
        crate::set_presentation_selected_keys(
            world,
            state,
            list,
            &[UISelectionKey::Integer(0), UISelectionKey::Integer(1)],
        )
        .unwrap();
        state.collections.projection_mut(0).unwrap().selection_anchor = Some(UISelectionKey::Integer(1));
        let list_entity = state.resolve(world, list).unwrap();
        crate::systems::scroll::scroll_to(world, state, list_entity, [0.0, 2007.0]).unwrap();
    });
    ui_layout_system(&mut source_world);
    let bytes = with_canvas_mut(&mut source_world, source_entity, |world, state| {
        assert_eq!(state.focused_node, None);
        crate::apply_presentation_collection_diff(
            world,
            state,
            UICollectionId::from_name("rows"),
            &[crate::UICollectionChange::Move {
                key: UISelectionKey::Integer(0),
                after: Some(UISelectionKey::Integer(999)),
            }],
        )
        .unwrap();
        assert_eq!(state.logical_focus.as_ref().unwrap().key, UISelectionKey::Integer(0));
        crate::snapshot::capture(world, state).unwrap()
    });
    let (mut target_world, target_entity) = input_canvas(MARKUP, 300, 200);
    with_canvas_mut(&mut target_world, target_entity, |world, state| {
        crate::snapshot::restore(world, state, &bytes).unwrap();
        assert_eq!(state.focused_node, None);
        assert_eq!(state.logical_focus.as_ref().unwrap().key, UISelectionKey::Integer(0));
        assert_eq!(
            state.collections.projection(0).unwrap().selection_anchor,
            Some(UISelectionKey::Integer(1))
        );
        let list = state.element_handle(world, "list").unwrap();
        assert_eq!(
            crate::presentation_selected_keys(world, state, list).unwrap(),
            vec![UISelectionKey::Integer(0), UISelectionKey::Integer(1)]
        );
        assert!(
            state
                .collection_item_handle(world, list, &UISelectionKey::Integer(0), "position")
                .is_none()
        );
    });
    ui_style_resolution_system(&mut target_world);
    ui_layout_system(&mut target_world);
    with_canvas_mut(&mut target_world, target_entity, |world, state| {
        let list_handle = state.element_handle(world, "list").unwrap();
        let list = state.resolve(world, list_handle).unwrap();
        crate::systems::scroll::scroll_to(world, state, list, [0.0, 1_000_000.0]).unwrap();
    });
    ui_layout_system(&mut target_world);
    let store = target_world.resource::<UIDocumentStore>();
    let state = store.get(target_entity).unwrap();
    let list_handle = state.element_handle(&target_world, "list").unwrap();
    let row = state
        .collection_item_handle(&target_world, list_handle, &UISelectionKey::Integer(0), "position")
        .unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(&target_world, row).unwrap()));
    assert_eq!(state.read_text(&target_world, row).unwrap().as_deref(), Some("999"));
    assert_eq!(
        state.collections.projection(0).unwrap().selection_anchor,
        Some(UISelectionKey::Integer(1))
    );
}

use crate::test_support::systems::snapshot::MARKUP;
