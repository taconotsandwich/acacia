use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{MountedUiInstance, UiCollectionRecord, UiSelectionKey};
use acacia_ui_api::{UiCollectionId, UiEventId, UiEventPhase, UiPropertyId};

fn markup(mode: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; }}
list-view, tree-view {{ width: 200px; height: 100px; }}
button {{ width: 40px; height: 20px; }}
</style><ui-template name="row"><div id="row" data-item-key="$key"><button id="button">Edit</button></div></ui-template></head><body>
<list-view id="list" selection-mode="{mode}" data-items="rows" data-item-template="row" item-height="20" overscan="1"></list-view>
<button id="outside">Outside</button></body></html>"#
    )
}
fn key(value: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(value)
}
fn collection() -> UiCollectionId {
    UiCollectionId::from_name("rows")
}
fn fill(state: &mut MountedUiInstance, count: i64) {
    crate::replace_presentation_collection(
        state,
        collection(),
        (0..count)
            .map(|index| UiCollectionRecord::new(key(index), vec![]))
            .collect(),
    )
    .unwrap();
}
fn layout(world: &mut acacia_ecs::World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
}
fn scroll(state: &mut MountedUiInstance, offset: f32) {
    let list = state
        .resolve(state.element_handle("list").unwrap())
        .unwrap();
    crate::systems::scroll::scroll_to(state, list, [0.0, offset]).unwrap();
}
fn focus_key(
    state: &mut MountedUiInstance,
    canvas: acacia_core::Entity,
    value: i64,
    local: &str,
) -> acacia_ui_api::UiElementId {
    crate::try_presentation_collection_focus(
        state,
        None,
        canvas,
        state.element_handle("list").unwrap(),
        &key(value),
        local,
    )
    .unwrap()
}
fn focused_key(state: &MountedUiInstance) -> Option<UiSelectionKey> {
    state
        .focused_node
        .and_then(|node| state.collection_focus_at(node))
        .map(|focus| focus.key)
}

#[test]
fn removing_a_focused_record_publishes_its_replacement_once() {
    let (mut world, canvas) = input_canvas(&markup("single"), 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        3,
    );
    layout(&mut world);
    focus_key(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        canvas,
        1,
        "",
    );
    crate::systems::selection_actions::flush_world(&world);
    let cursor = world.resource::<crate::UiActionStream>().next_cursor();
    crate::apply_presentation_collection_diff(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        collection(),
        &[crate::UiCollectionChange::Remove { key: key(1) }],
    )
    .unwrap();
    layout(&mut world);
    crate::systems::selection_actions::flush_world(&world);
    crate::systems::selection_actions::flush_world(&world);
    let stream = world.resource::<crate::UiActionStream>();
    let changes: Vec<_> = stream
        .iter_with_arena()
        .filter(|(record, _)| {
            record.event.sequence >= cursor
                && matches!(
                    record.event.what(),
                    (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Focus, UiEventPhase::End)
                )
        })
        .map(|(record, _)| (record.event.what(), record.event.collection_key.get()))
        .collect();
    assert_eq!(
        changes,
        vec![
            (
                (UiEventId::Focus, UiEventPhase::End),
                Some(acacia_ui_api::UiCollectionKey::integer(1))
            ),
            (
                (UiEventId::Focus, UiEventPhase::Start),
                Some(acacia_ui_api::UiCollectionKey::integer(2))
            ),
        ]
    );
}

#[test]
pub(super) fn keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus() {
    let (mut world, canvas) = input_canvas(&markup("single"), 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        1000,
    );
    layout(&mut world);
    let stale;
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        stale = focus_key(state, canvas, 0, "button");
        scroll(state, 2000.0);
    }
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        assert!(state.focused_node.is_none());
        assert_eq!(state.logical_focus.as_ref().unwrap().key, key(0));
        assert_eq!(state.resolve(stale), Err(crate::UiHandleRefusal::Stale));
    }
    super::ui_input_system(&mut world);
    scroll(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        0.0,
    );
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        let fresh = state
            .collection_item_handle(state.element_handle("list").unwrap(), &key(0), "button")
            .unwrap();
        assert_ne!(stale, fresh);
        assert_eq!(state.focused_node, Some(state.resolve(fresh).unwrap()));
        scroll(state, 2000.0);
    }
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        crate::try_presentation_focus(
            state,
            None,
            canvas,
            state.element_handle("outside").unwrap(),
        )
        .unwrap();
        scroll(state, 0.0);
    }
    layout(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        state.focused_node,
        Some(
            state
                .resolve(state.element_handle("outside").unwrap())
                .unwrap()
        )
    );
    assert!(state.logical_focus.is_none());
}

#[test]
fn keyed_navigation_reaches_unmounted_rows_and_home_end_select_logical_keys() {
    let (mut world, canvas) = input_canvas(&markup("single"), 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        1000,
    );
    layout(&mut world);
    focus_key(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        canvas,
        5,
        "",
    );
    layout(&mut world);
    for (input, expected) in [("ArrowDown", 6), ("End", 999), ("Home", 0)] {
        super::tap_key(&mut world, &[], input);
        layout(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(focused_key(state), Some(key(expected)), "{input}");
        let list = state.element_handle("list").unwrap();
        assert_eq!(
            crate::presentation_selected_key(state, list),
            Ok(Some(key(expected)))
        );
        assert_eq!(
            crate::presentation_selected_index(state, list),
            Ok(Some(expected))
        );
        assert!(state.collections.projection(0).unwrap().items.len() <= 8);
    }
}

#[test]
fn keyed_selection_prunes_atomically_and_never_selects_a_recycled_position() {
    let (mut world, canvas) = input_canvas(&markup("single"), 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        1000,
    );
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        let list = state.element_handle("list").unwrap();
        crate::set_presentation_selected_index(state, list, Some(2)).unwrap();
        assert_eq!(
            crate::presentation_selected_key(state, list),
            Ok(Some(key(2)))
        );
        assert!(crate::set_presentation_selected_key(state, list, Some(key(5000))).is_err());
        scroll(state, 2000.0);
    }
    layout(&mut world);
    crate::systems::selection_actions::flush_world(&world);
    let start = world.resource::<crate::UiActionStream>().next_cursor();
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        assert!(
            state
                .collections
                .projection(0)
                .unwrap()
                .mounted
                .iter()
                .all(|(_, item)| !state
                    .view()
                    .is_selected(state.collections.projection(0).unwrap().items[*item].root))
        );
        crate::apply_presentation_collection_diff(
            state,
            collection(),
            &[
                crate::UiCollectionChange::Remove { key: key(1) },
                crate::UiCollectionChange::Remove { key: key(2) },
            ],
        )
        .unwrap();
    }
    crate::systems::selection_actions::flush_world(&world);
    let stream = world.resource::<crate::UiActionStream>();
    let events: Vec<_> = stream
        .iter_with_arena()
        .filter(|(record, _)| {
            record.event.sequence >= start
                && matches!(
                    record.event.changed(),
                    Some(UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEYS)
                )
        })
        .collect();
    assert_eq!(events.len(), 1);
    // An emptied selection has no position to report, so its keys are the
    // one change published.
    assert_eq!(
        events[0].0.event.subject,
        acacia_ui_api::UiPropertyId::SELECTED_KEYS.get()
    );
    let acacia_ui_api::UiActionPayloadData::Value(value) =
        events[0].0.event.payload.data().unwrap()
    else {
        panic!("selection event");
    };
    let Ok(acacia_ui_api::UiValueData::CollectionKeys(keys)) = value.data() else {
        panic!("selection keys");
    };
    assert!(keys.is_empty());
}

#[test]
pub(super) fn keyed_multiple_selection_ranges_follow_logical_rows() {
    let (mut world, canvas) = input_canvas(&markup("multiple"), 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        20,
    );
    layout(&mut world);
    super::click_at(&mut world, [100.0, 10.0]);
    super::tap_key(&mut world, &["ShiftLeft"], "ArrowDown");
    layout(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        crate::presentation_selected_keys(state, state.element_handle("list").unwrap()),
        Ok(vec![key(0), key(1)])
    );
}

#[test]
fn keyed_tree_collapse_restores_focus_and_anchor_to_the_visible_parent() {
    let markup = markup("single").replace("list-view", "tree-view");
    let (mut world, canvas) = input_canvas(&markup, 300, 300);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        let records = std::iter::once(UiCollectionRecord::new(key(0), vec![]))
            .chain(
                (1..100)
                    .map(|index| UiCollectionRecord::new(key(index), vec![]).with_parent(key(0))),
            )
            .collect();
        crate::replace_presentation_collection(state, collection(), records).unwrap();
    }
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        focus_key(state, canvas, 50, "");
        crate::set_presentation_selected_key(
            state,
            state.element_handle("list").unwrap(),
            Some(key(50)),
        )
        .unwrap();
    }
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        crate::set_presentation_tree_expanded(
            state,
            state.element_handle("list").unwrap(),
            &key(0),
            false,
        )
        .unwrap();
    }
    layout(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    let list = state.element_handle("list").unwrap();
    assert_eq!(focused_key(state), Some(key(0)));
    assert_eq!(
        state.nodes[state.resolve(list).unwrap() as usize].scroll_offset[1],
        0.0
    );
    assert_eq!(
        crate::presentation_selected_key(state, list),
        Ok(Some(key(50)))
    );
    assert_eq!(crate::presentation_selected_index(state, list), Ok(None));
}

#[test]
fn keyed_removal_moves_focus_and_anchor_to_the_next_surviving_record() {
    let (mut world, canvas) = input_canvas(&markup("single"), 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap(),
        1000,
    );
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        focus_key(state, canvas, 100, "");
    }
    layout(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap();
        scroll(state, 2007.0);
        crate::apply_presentation_collection_diff(
            state,
            collection(),
            &[crate::UiCollectionChange::Remove { key: key(100) }],
        )
        .unwrap();
    }
    layout(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(focused_key(state), Some(key(101)));
    let row = state
        .collection_item_handle(state.element_handle("list").unwrap(), &key(101), "row")
        .unwrap();
    assert_eq!(
        state.layout_rect(state.resolve(row).unwrap()).unwrap().y,
        -7.0
    );
}
