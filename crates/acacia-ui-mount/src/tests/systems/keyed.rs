use super::{UiDocumentStore, input_canvas};
use crate::UiCollectionRecord;
use acacia_ui_api::{UiEventId, UiEventPhase, UiPropertyId};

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

use crate::test_support::systems::keyed::{
    collection, fill, focus_key, focused_key, key, layout, markup, scroll,
};
