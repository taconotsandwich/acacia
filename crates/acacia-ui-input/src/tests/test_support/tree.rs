use super::{UIDocumentStore, input_canvas, tap_key, ui_layout_system, ui_style_resolution_system, with_canvas_mut};
use acacia_ui_mount::test_support::systems::tree::{MARKUP, fill, key};

pub fn tree_keyboard_expands_and_navigates_the_hierarchy() {
    let (mut world, entity) = input_canvas(MARKUP, 300, 300);
    with_canvas_mut(&mut world, entity, |world, state| {
        fill(world, state);
        let tree = state.element_handle(world, "tree").unwrap();
        let root = state.collection_item_handle(world, tree, &key(1), "row").unwrap();
        state.focused_node = Some(state.resolve(world, root).unwrap());
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let tree = state.element_handle(&world, "tree").unwrap();
        let child = state.collection_item_handle(&world, tree, &key(2), "row").unwrap();
        assert_eq!(state.focused_node, Some(state.resolve(&world, child).unwrap()));
    }
    tap_key(&mut world, &[], "ArrowLeft");
    tap_key(&mut world, &[], "ArrowLeft");
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let tree = state.element_handle(&world, "tree").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_tree_expanded(&world, state, tree, &key(1)),
        Ok(false)
    );
}
