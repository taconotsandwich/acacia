use super::{UiDocumentStore, input_canvas, tap_key, ui_layout_system, ui_style_resolution_system};
use acacia_ui_mount::test_support::systems::tree::{MARKUP, fill, key};

#[test]
fn tree_pointer_invocation_expands_and_collapses_the_same_record() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    super::click_at(&mut world, [60.0, 10.0]);
    tap_key(&mut world, &[], "Enter");
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle("tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(state, tree),
            Ok(vec![key(1)])
        );
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(state, tree, &key(1)),
            Ok(false)
        );
    }
    super::click_at(&mut world, [60.0, 30.0]);
    for (press, release) in [([8.0, 10.0], [60.0, 10.0]), ([60.0, 10.0], [8.0, 10.0])] {
        super::pointer_frame(&mut world, press, &["LeftButton"]);
        super::pointer_frame(&mut world, release, &[]);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle("tree").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(state, tree),
            Ok(vec![key(4)])
        );
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(state, tree, &key(1)),
            Ok(false)
        );
    }
    for button in ["RightButton", "MiddleButton"] {
        super::pointer_frame(&mut world, [8.0, 10.0], &[button]);
        super::pointer_frame(&mut world, [8.0, 10.0], &[]);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(
                state,
                state.element_handle("tree").unwrap(),
                &key(1)
            ),
            Ok(false),
            "{button} must not invoke the tree row"
        );
    }
    for expanded in [true, false] {
        let cursor = world
            .resource::<acacia_ui_mount::UiActionStream>()
            .next_cursor();
        super::click_at(&mut world, [8.0, 10.0]);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(
                state,
                state.element_handle("tree").unwrap(),
                &key(1)
            ),
            Ok(expanded)
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(
                state,
                state.element_handle("tree").unwrap()
            ),
            Ok(vec![key(4)]),
            "folding must preserve the selected record"
        );
        let bytes = world
            .resource::<acacia_ui_mount::UiActionStream>()
            .read(acacia_ui_api::UiActionCursor::new(cursor), Some(entity))
            .unwrap();
        let message = acacia_ui_api::UiMessage::parse(&bytes).unwrap();
        let batch = message.root::<acacia_ui_api::UiActionBatch>().unwrap();
        let actions = message.list(batch.events).unwrap();
        let action = actions
            .iter()
            .rev()
            .find(|action| action.changed() == Some(acacia_ui_api::UiPropertyId::VALUE))
            .unwrap();
        assert_eq!(action.collection_view.get(), state.element_handle("tree"));
        assert_eq!(
            action.collection_key.get(),
            Some(acacia_ui_api::UiCollectionKey::integer(1))
        );
        assert_eq!(message.string(action.authored_id).unwrap(), "row");
    }
}

#[test]
fn tree_touch_disclosure_uses_the_transformed_gutter() {
    let markup = MARKUP.replace("width: 200px; height: 100px;", "width: 200px; height: 100px; transform: translate(40px, 20px) scale(2); transform-origin: 0 0;");
    let (mut world, entity) = input_canvas(&markup, 500, 500);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    for point in [[56.0, 40.0], [160.0, 40.0]] {
        for held in [true, false] {
            super::drive_contacts(&mut world, &[(1, point, held)]);
            super::route_frame(&mut world);
        }
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_tree_expanded(
                state,
                state.element_handle("tree").unwrap(),
                &key(1)
            ),
            Ok(true)
        );
    }
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_keys(state, state.element_handle("tree").unwrap()),
        Ok(vec![key(1)])
    );
}

#[test]
pub(in crate::systems) fn tree_keyboard_expands_and_navigates_the_hierarchy() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        fill(state);
        let root = state
            .collection_item_handle(state.element_handle("tree").unwrap(), &key(1), "row")
            .unwrap();
        state.focused_node = Some(state.resolve(root).unwrap());
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let child = state
            .collection_item_handle(state.element_handle("tree").unwrap(), &key(2), "row")
            .unwrap();
        assert_eq!(state.focused_node, Some(state.resolve(child).unwrap()));
    }
    tap_key(&mut world, &[], "ArrowLeft");
    tap_key(&mut world, &[], "ArrowLeft");
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_tree_expanded(
            state,
            state.element_handle("tree").unwrap(),
            &key(1)
        ),
        Ok(false)
    );
}
