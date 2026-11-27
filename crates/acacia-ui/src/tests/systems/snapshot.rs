use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{UiCollectionId, UiCollectionRecord, UiSelectionKey};

const MARKUP: &str = r#"<html><head><style>
    html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
    list-view { width: 200px; height: 100px; } .row { height: 40px; }
    </style><ui-template name="row"><div id="row" class="row" data-item-key="$key">
    <span id="position" focusable="true" data-bind-text="$index"></span></div></ui-template></head><body>
    <list-view id="list" selection-mode="multiple" data-items="rows" data-item-template="row" estimated-item-height="20" overscan="1"></list-view>
    </body></html>"#;

#[test]
fn snapshot_restores_measured_offscreen_keys_before_resolving_their_state() {
    let (mut source_world, source_entity) = input_canvas(MARKUP, 300, 200);
    {
        let state = source_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(source_entity)
            .unwrap();
        crate::replace_presentation_collection(
            state,
            UiCollectionId::from_name("rows"),
            (0..1000)
                .map(|key| UiCollectionRecord::new(UiSelectionKey::Integer(key), vec![]))
                .collect(),
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut source_world);
    ui_layout_system(&mut source_world);
    let old;
    {
        let state = source_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(source_entity)
            .unwrap();
        let list = state.element_handle("list").unwrap();
        old = state
            .collection_item_handle(list, &UiSelectionKey::Integer(0), "position")
            .unwrap();
        crate::systems::scroll::scroll_to(state, state.resolve(list).unwrap(), [0.0, 1007.0])
            .unwrap();
    }
    ui_layout_system(&mut source_world);
    let (bytes, key, offset, measured);
    {
        let state = source_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(source_entity)
            .unwrap();
        assert!(state.resolve(old).is_err());
        let projection = state.collections.projection(0).unwrap();
        key = projection.mounted[1].0.clone();
        measured = projection.rows.heights.clone();
        let row = state
            .collection_item_handle(state.element_handle("list").unwrap(), &key, "position")
            .unwrap();
        state.write_text(row, "survives recycling").unwrap();
        state.focused_node = Some(state.resolve(row).unwrap());
        offset = state.nodes[state
            .resolve(state.element_handle("list").unwrap())
            .unwrap() as usize]
            .scroll_offset;
        bytes = crate::snapshot::capture(state).unwrap();
    }
    let (mut target_world, target_entity) = input_canvas(MARKUP, 300, 200);
    {
        let state = target_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(target_entity)
            .unwrap();
        crate::snapshot::restore(state, &bytes).unwrap();
        let row = state
            .collection_item_handle(state.element_handle("list").unwrap(), &key, "position")
            .unwrap();
        assert_eq!(
            state.read_text(row).unwrap().as_deref(),
            Some("survives recycling")
        );
        assert_eq!(state.focused_node, Some(state.resolve(row).unwrap()));
        assert_eq!(
            state.collections.projection(0).unwrap().rows.heights,
            measured
        );
        assert_eq!(
            state.nodes[state
                .resolve(state.element_handle("list").unwrap())
                .unwrap() as usize]
                .scroll_offset,
            offset
        );
    }
    ui_style_resolution_system(&mut target_world);
    ui_layout_system(&mut target_world);
    let store = target_world.resource::<UiDocumentStore>();
    let state = store.get(target_entity).unwrap();
    let row = state
        .collection_item_handle(state.element_handle("list").unwrap(), &key, "position")
        .unwrap();
    assert_eq!(
        state.read_text(row).unwrap().as_deref(),
        Some("survives recycling")
    );
    assert_eq!(state.focused_node, Some(state.resolve(row).unwrap()));
}

#[test]
fn snapshot_preserves_offscreen_logical_focus_and_range_anchor_across_reorder() {
    let (mut source_world, source_entity) = input_canvas(MARKUP, 300, 200);
    {
        let state = source_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(source_entity)
            .unwrap();
        crate::replace_presentation_collection(
            state,
            UiCollectionId::from_name("rows"),
            (0..1000)
                .map(|key| UiCollectionRecord::new(UiSelectionKey::Integer(key), vec![]))
                .collect(),
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut source_world);
    ui_layout_system(&mut source_world);
    {
        let state = source_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(source_entity)
            .unwrap();
        let list = state.element_handle("list").unwrap();
        let row = state
            .collection_item_handle(list, &UiSelectionKey::Integer(0), "position")
            .unwrap();
        crate::systems::focus::seat_focus(
            state,
            Some(state.resolve(row).unwrap()),
            crate::UiFocusModality::Keyboard,
        );
        crate::set_presentation_selected_keys(
            state,
            list,
            &[UiSelectionKey::Integer(0), UiSelectionKey::Integer(1)],
        )
        .unwrap();
        state
            .collections
            .projection_mut(0)
            .unwrap()
            .selection_anchor = Some(UiSelectionKey::Integer(1));
        crate::systems::scroll::scroll_to(state, state.resolve(list).unwrap(), [0.0, 2007.0])
            .unwrap();
    }
    ui_layout_system(&mut source_world);
    let bytes;
    {
        let state = source_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(source_entity)
            .unwrap();
        assert_eq!(state.focused_node, None);
        crate::apply_presentation_collection_diff(
            state,
            UiCollectionId::from_name("rows"),
            &[crate::UiCollectionChange::Move {
                key: UiSelectionKey::Integer(0),
                after: Some(UiSelectionKey::Integer(999)),
            }],
        )
        .unwrap();
        assert_eq!(
            state.logical_focus.as_ref().unwrap().key,
            UiSelectionKey::Integer(0)
        );
        bytes = crate::snapshot::capture(state).unwrap();
    }
    let (mut target_world, target_entity) = input_canvas(MARKUP, 300, 200);
    {
        let state = target_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(target_entity)
            .unwrap();
        crate::snapshot::restore(state, &bytes).unwrap();
        assert_eq!(state.focused_node, None);
        assert_eq!(
            state.logical_focus.as_ref().unwrap().key,
            UiSelectionKey::Integer(0)
        );
        assert_eq!(
            state.collections.projection(0).unwrap().selection_anchor,
            Some(UiSelectionKey::Integer(1))
        );
        let list = state.element_handle("list").unwrap();
        assert_eq!(
            crate::presentation_selected_keys(state, list).unwrap(),
            vec![UiSelectionKey::Integer(0), UiSelectionKey::Integer(1)]
        );
        assert!(
            state
                .collection_item_handle(list, &UiSelectionKey::Integer(0), "position")
                .is_none()
        );
    }
    ui_style_resolution_system(&mut target_world);
    ui_layout_system(&mut target_world);
    {
        let state = target_world
            .resource_mut::<UiDocumentStore>()
            .get_mut(target_entity)
            .unwrap();
        let list = state
            .resolve(state.element_handle("list").unwrap())
            .unwrap();
        crate::systems::scroll::scroll_to(state, list, [0.0, 1_000_000.0]).unwrap();
    }
    ui_layout_system(&mut target_world);
    let store = target_world.resource::<UiDocumentStore>();
    let state = store.get(target_entity).unwrap();
    let row = state
        .collection_item_handle(
            state.element_handle("list").unwrap(),
            &UiSelectionKey::Integer(0),
            "position",
        )
        .unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(row).unwrap()));
    assert_eq!(state.read_text(row).unwrap().as_deref(), Some("999"));
    assert_eq!(
        state.collections.projection(0).unwrap().selection_anchor,
        Some(UiSelectionKey::Integer(1))
    );
}
