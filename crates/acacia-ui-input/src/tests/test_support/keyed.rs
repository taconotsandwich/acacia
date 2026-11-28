use super::{UiDocumentStore, input_canvas};
use {
    acacia_ui_mount::test_support::systems::keyed::fill,
    acacia_ui_mount::test_support::systems::keyed::focus_key,
    acacia_ui_mount::test_support::systems::keyed::key,
    acacia_ui_mount::test_support::systems::keyed::layout,
    acacia_ui_mount::test_support::systems::keyed::markup,
    acacia_ui_mount::test_support::systems::keyed::scroll,
};

pub fn keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus() {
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

pub fn keyed_multiple_selection_ranges_follow_logical_rows() {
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
