use super::{UiDocumentStore, input_canvas, tap_key, ui_layout_system, ui_style_resolution_system};
use acacia_ui_mount::test_support::systems::tree::{MARKUP, fill, key};

pub fn tree_keyboard_expands_and_navigates_the_hierarchy() {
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
