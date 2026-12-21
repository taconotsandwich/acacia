use super::{UIDocumentStore, input_canvas, tap_key, ui_layout_system, ui_style_resolution_system, with_canvas_mut};
use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::test_support::systems::tree::{MARKUP, fill, key};

#[test]
fn tree_pointer_invocation_expands_and_collapses_the_same_record() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    super::click_at(&mut world, [60.0, 10.0]);
    tap_key(&mut world, &[], "Enter");
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle(&world, "tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(&world, state, tree),
            Ok(vec![key(1)])
        );
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(&world, state, tree, &key(1)),
            Ok(false)
        );
    }
    super::click_at(&mut world, [60.0, 30.0]);
    for (press, release) in [([8.0, 10.0], [60.0, 10.0]), ([60.0, 10.0], [8.0, 10.0])] {
        super::pointer_frame(&mut world, press, &["LeftButton"]);
        super::pointer_frame(&mut world, release, &[]);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle(&world, "tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(&world, state, tree),
            Ok(vec![key(4)])
        );
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(&world, state, tree, &key(1)),
            Ok(false)
        );
    }
    for button in ["RightButton", "MiddleButton"] {
        super::pointer_frame(&mut world, [8.0, 10.0], &[button]);
        super::pointer_frame(&mut world, [8.0, 10.0], &[]);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle(&world, "tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(&world, state, tree, &key(1)),
            Ok(false),
            "{button} must not invoke the tree row"
        );
    }
    for expanded in [true, false] {
        let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
        super::click_at(&mut world, [8.0, 10.0]);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle(&world, "tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(&world, state, tree, &key(1)),
            Ok(expanded)
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(&world, state, tree),
            Ok(vec![key(4)]),
            "folding must preserve the selected record"
        );
        let (_, events) = world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_events_since(cursor, Some(entity));
        let event = events
            .iter()
            .rev()
            .find(|event| event.changed() == Some(acacia_ui_api::UIPropertyId::VALUE))
            .unwrap();
        assert_eq!(event.collection_view(), Some(tree));
        assert_eq!(
            event.collection_key(),
            Some(&acacia_ui_api::presentation::UICollectionKey::Integer(1))
        );
        assert_eq!(event.authored_id(), "row");
    }
}

#[test]
fn tree_touch_disclosure_uses_the_transformed_gutter() {
    let markup = MARKUP.replace(
        "width: 200px; height: 100px;",
        "width: 200px; height: 100px; transform: translate(40px, 20px) scale(2); transform-origin: 0 0;",
    );
    let (mut world, entity) = input_canvas(&markup, 500, 500);
    with_canvas_mut(&mut world, entity, fill);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    for point in [[56.0, 40.0], [160.0, 40.0]] {
        for held in [true, false] {
            super::drive_contacts(&mut world, &[(1, point, held)]);
            super::route_frame(&mut world);
        }
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle(&world, "tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(&world, state, tree, &key(1)),
            Ok(true)
        );
    }
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let tree = state.element_handle(&world, "tree").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_keys(&world, state, tree),
        Ok(vec![key(1)])
    );
}

#[test]
pub(crate) fn tree_keyboard_expands_and_navigates_the_hierarchy() {
    crate::test_support::tree::tree_keyboard_expands_and_navigates_the_hierarchy();
}
