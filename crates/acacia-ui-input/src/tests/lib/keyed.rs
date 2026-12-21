use super::{UIDocumentStore, UIWorldViews, input_canvas, with_canvas_mut};
use {
    acacia_ui_mount::test_support::systems::keyed::fill, acacia_ui_mount::test_support::systems::keyed::focus_key,
    acacia_ui_mount::test_support::systems::keyed::focused_key, acacia_ui_mount::test_support::systems::keyed::key,
    acacia_ui_mount::test_support::systems::keyed::layout, acacia_ui_mount::test_support::systems::keyed::markup,
};

#[test]
pub(crate) fn keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus() {
    crate::test_support::keyed::keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus();
}

#[test]
fn keyed_navigation_reaches_unmounted_rows_and_home_end_select_logical_keys() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 1000));
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        focus_key(world, state, canvas, 5, "");
    });
    layout(&mut world);
    // The list shows five 20-pixel rows, so a page is five rows.
    for (input, expected) in [
        ("ArrowDown", 6),
        ("PageDown", 11),
        ("PageUp", 6),
        ("End", 999),
        ("PageUp", 994),
        ("Home", 0),
    ] {
        super::tap_key(&mut world, &[], input);
        layout(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(focused_key(&world, state), Some(key(expected)), "{input}");
        let list = state.element_handle(&world, "list").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_key(&world, state, list),
            Ok(Some(key(expected)))
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(&world, state, list),
            Ok(Some(expected))
        );
        let list_node = state.resolve(&world, list).unwrap();
        let views = UIWorldViews::new(&world);
        assert!(views.tree(state).element_children(list_node).count() <= 8);
    }
}

#[test]
pub(crate) fn keyed_multiple_selection_ranges_follow_logical_rows() {
    crate::test_support::keyed::keyed_multiple_selection_ranges_follow_logical_rows();
}
