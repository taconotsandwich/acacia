use super::{UIDocumentStore, input_canvas};
use crate::UICollectionRecord;
use crate::action_events::UIActionQueueExt;
use crate::ecs_dom::UIWorldViews;
use crate::test_support::systems::with_canvas_mut;
use acacia_ui_api::{UIEventId, UIEventPhase, UIPropertyId};

#[test]
fn removing_a_focused_record_publishes_its_replacement_once() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        focus_key(world, state, canvas, 1, "");
    });
    crate::systems::selection_actions::flush_world(&world);
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    with_canvas_mut(&mut world, canvas, |world, state| {
        crate::apply_presentation_collection_diff(
            world,
            state,
            collection(),
            &[crate::UICollectionChange::Remove { key: key(1) }],
        )
        .unwrap();
    });
    layout(&mut world);
    crate::systems::selection_actions::flush_world(&world);
    crate::systems::selection_actions::flush_world(&world);
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let changes: Vec<_> = stream
        .ui_actions_with_arena()
        .into_iter()
        .filter(|(record, _)| {
            record.event.sequence >= cursor
                && matches!(
                    record.event.what(),
                    (UIEventId::Focus, UIEventPhase::Start) | (UIEventId::Focus, UIEventPhase::End)
                )
        })
        .map(|(record, _)| (record.event.what(), record.event.collection_key.get()))
        .collect();
    assert_eq!(
        changes,
        vec![
            (
                (UIEventId::Focus, UIEventPhase::End),
                Some(acacia_ui_api::UICollectionKey::integer(1))
            ),
            (
                (UIEventId::Focus, UIEventPhase::Start),
                Some(acacia_ui_api::UICollectionKey::integer(2))
            ),
        ]
    );
}

#[test]
fn keyed_selection_prunes_atomically_and_never_selects_a_recycled_position() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 1000));
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let list = state.element_handle(world, "list").unwrap();
        crate::set_presentation_selected_index(world, state, list, Some(2)).unwrap();
        assert_eq!(crate::presentation_selected_key(world, state, list), Ok(Some(key(2))));
        assert!(crate::set_presentation_selected_key(world, state, list, Some(key(5000))).is_err());
        scroll(world, state, 2000.0);
    });
    layout(&mut world);
    crate::systems::selection_actions::flush_world(&world);
    let start = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    with_canvas_mut(&mut world, canvas, |world, state| {
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(
                state
                    .collections
                    .projection(0)
                    .unwrap()
                    .mounted
                    .iter()
                    .all(|(_, item)| !view.is_selected(item.root))
            );
        }
        crate::apply_presentation_collection_diff(
            world,
            state,
            collection(),
            &[
                crate::UICollectionChange::Remove { key: key(1) },
                crate::UICollectionChange::Remove { key: key(2) },
            ],
        )
        .unwrap();
    });
    crate::systems::selection_actions::flush_world(&world);
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let events: Vec<_> = stream
        .ui_actions_with_arena()
        .into_iter()
        .filter(|(record, _)| {
            record.event.sequence >= start
                && matches!(
                    record.event.changed(),
                    Some(UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEYS)
                )
        })
        .collect();
    assert_eq!(events.len(), 1);
    // An emptied selection has no position to report, so its keys are the
    // one change published.
    assert_eq!(
        events[0].0.event.subject,
        acacia_ui_api::UIPropertyId::SELECTED_KEYS.value()
    );
    let acacia_ui_api::UIActionPayloadData::Value(value) = events[0].0.event.payload.data().unwrap() else {
        panic!("selection event");
    };
    let Ok(acacia_ui_api::UIValueData::CollectionKeys(keys)) = value.data() else {
        panic!("selection keys");
    };
    assert!(keys.is_empty());
}

#[test]
fn keyed_tree_collapse_restores_focus_and_anchor_to_the_visible_parent() {
    let markup = markup("false").replace("list-view", "tree-view");
    let (mut world, canvas) = input_canvas(&markup, 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let records = std::iter::once(UICollectionRecord::new(key(0), vec![]))
            .chain((1..100).map(|index| UICollectionRecord::new(key(index), vec![]).with_parent(key(0))))
            .collect();
        crate::replace_presentation_collection(world, state, collection(), records).unwrap();
    });
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        focus_key(world, state, canvas, 50, "");
        let list = state.element_handle(world, "list").unwrap();
        crate::set_presentation_selected_key(world, state, list, Some(key(50))).unwrap();
    });
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let list = state.element_handle(world, "list").unwrap();
        crate::set_presentation_tree_expanded(world, state, list, &key(0), false).unwrap();
    });
    layout(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let list = state.element_handle(&world, "list").unwrap();
    assert_eq!(focused_key(&world, state), Some(key(0)));
    let views = UIWorldViews::new(&world);
    assert_eq!(
        views.tree(state).scroll_offset(state.resolve(&world, list).unwrap())[1],
        0.0
    );
    assert_eq!(crate::presentation_selected_key(&world, state, list), Ok(Some(key(50))));
    assert_eq!(crate::presentation_selected_index(&world, state, list), Ok(None));
}

#[test]
fn keyed_removal_moves_focus_and_anchor_to_the_next_surviving_record() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 1000));
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        focus_key(world, state, canvas, 100, "");
    });
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        scroll(world, state, 2007.0);
        crate::apply_presentation_collection_diff(
            world,
            state,
            collection(),
            &[crate::UICollectionChange::Remove { key: key(100) }],
        )
        .unwrap();
    });
    layout(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(focused_key(&world, state), Some(key(101)));
    let list = state.element_handle(&world, "list").unwrap();
    let row = state.collection_item_handle(&world, list, &key(101), "row").unwrap();
    assert_eq!(
        state
            .layout_rect(&world, state.resolve(&world, row).unwrap())
            .unwrap()
            .y,
        -7.0
    );
}

use crate::test_support::systems::keyed::{collection, fill, focus_key, focused_key, key, layout, markup, scroll};
