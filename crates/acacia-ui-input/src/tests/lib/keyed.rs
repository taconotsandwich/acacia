use super::{UiDocumentStore, input_canvas};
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
    fill(world.resource_mut::<UiDocumentStore>().get_mut(canvas).unwrap(), 1000);
    layout(&mut world);
    focus_key(
        world.resource_mut::<UiDocumentStore>().get_mut(canvas).unwrap(),
        canvas,
        5,
        "",
    );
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
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(focused_key(state), Some(key(expected)), "{input}");
        let list = state.element_handle("list").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_key(state, list),
            Ok(Some(key(expected)))
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(state, list),
            Ok(Some(expected))
        );
        let list_node = state.resolve(list).unwrap();
        assert!(state.view().element_children(list_node).count() <= 8);
    }
}

#[test]
pub(crate) fn keyed_multiple_selection_ranges_follow_logical_rows() {
    crate::test_support::keyed::keyed_multiple_selection_ranges_follow_logical_rows();
}
