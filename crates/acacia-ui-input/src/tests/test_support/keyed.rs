use super::{UIDocumentStore, input_canvas, with_canvas_mut};
use {
    acacia_ui_mount::test_support::systems::keyed::fill, acacia_ui_mount::test_support::systems::keyed::focus_key,
    acacia_ui_mount::test_support::systems::keyed::key, acacia_ui_mount::test_support::systems::keyed::layout,
    acacia_ui_mount::test_support::systems::keyed::markup, acacia_ui_mount::test_support::systems::keyed::scroll,
};

pub fn keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 1000));
    layout(&mut world);
    let stale = with_canvas_mut(&mut world, canvas, |world, state| {
        let stale = focus_key(world, state, canvas, 0, "button");
        scroll(world, state, 2000.0);
        stale
    });
    layout(&mut world);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert!(state.focused_node.is_none());
        assert_eq!(state.logical_focus.as_ref().unwrap().key, key(0));
        assert_eq!(
            state.resolve(&world, stale),
            Err(acacia_ui_mount::UIHandleRefusal::Stale)
        );
    }
    super::step_ui_input(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| scroll(world, state, 0.0));
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let list = state.element_handle(world, "list").unwrap();
        let fresh = state.collection_item_handle(world, list, &key(0), "button").unwrap();
        assert_ne!(stale, fresh);
        assert_eq!(state.focused_node, Some(state.resolve(world, fresh).unwrap()));
        scroll(world, state, 2000.0);
    });
    layout(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let outside = state.element_handle(world, "outside").unwrap();
        acacia_ui_mount::try_presentation_focus(world, state, None, canvas, outside).unwrap();
        scroll(world, state, 0.0);
    });
    layout(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let outside = state.element_handle(&world, "outside").unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(&world, outside).unwrap()));
    assert!(state.logical_focus.is_none());
}

pub fn keyed_multiple_selection_ranges_follow_logical_rows() {
    let (mut world, canvas) = input_canvas(&markup("true"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 20));
    layout(&mut world);
    super::click_at(&mut world, [100.0, 10.0]);
    super::tap_key(&mut world, &["ShiftLeft"], "ArrowDown");
    layout(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let list = state.element_handle(&world, "list").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_keys(&world, state, list),
        Ok(vec![key(0), key(1)])
    );
}
