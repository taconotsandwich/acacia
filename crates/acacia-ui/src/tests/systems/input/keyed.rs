use super::{UiDocumentStore, input_canvas};
use acacia_ui_mount::test_support::systems::keyed::{
    fill, focus_key, focused_key, key, layout, markup, scroll,
};

#[test]
pub(in crate::systems) fn keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus()
 {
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
        assert_eq!(
            state.resolve(stale),
            Err(acacia_ui_mount::UiHandleRefusal::Stale)
        );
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
        acacia_ui_mount::try_presentation_focus(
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
            acacia_ui_mount::presentation_selected_key(state, list),
            Ok(Some(key(expected)))
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(state, list),
            Ok(Some(expected))
        );
        assert!(state.collections.projection(0).unwrap().items.len() <= 8);
    }
}

#[test]
pub(in crate::systems) fn keyed_multiple_selection_ranges_follow_logical_rows() {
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
        acacia_ui_mount::presentation_selected_keys(state, state.element_handle("list").unwrap()),
        Ok(vec![key(0), key(1)])
    );
}
