use super::*;
use acacia_ui_mount::test_support::{Work, take};
use {
    acacia_ui_draw::test_support::retained_collections::fixture,
    acacia_ui_draw::test_support::retained_collections::item,
    acacia_ui_draw::test_support::retained_collections::replace_oldest,
    acacia_ui_draw::test_support::retained_collections::settle,
    acacia_ui_draw::test_support::retained_collections::state_mut,
};

#[path = "retained_collections/recycle.rs"]
mod recycle;
#[test]
fn retained_collections_pointer_dispatch_uses_current_generations_in_the_streaming_frame() {
    let (mut world, entity) = fixture(3);
    pointer_frame(&mut world, [120.5, 10.0], &[]);
    let old = item(&canvas(&world, entity), 0);
    let kept = item(&canvas(&world, entity), 1);
    let old_node = canvas(&world, entity).resolve(old).unwrap();
    assert_eq!(canvas(&world, entity).hovered_node, Some(old_node));
    state_mut(&mut world, entity).write_class(old, "edited", true).unwrap();
    take();
    replace_oldest(&mut world, entity, 0, 3);
    let fresh = item(&canvas(&world, entity), 3);
    assert_ne!(fresh, old);
    assert_eq!(
        canvas(&world, entity).resolve(old),
        Err(acacia_ui_mount::UIHandleRefusal::Stale)
    );
    assert!(canvas(&world, entity).resolve(kept).is_ok());
    let fresh_node = canvas(&world, entity).resolve(fresh).unwrap();
    assert_eq!(fresh_node, old_node, "the retired copy is reused with a new generation");
    assert!(
        !canvas(&world, entity)
            .classes_at(fresh_node)
            .iter()
            .any(|name| name == "edited")
    );
    settle(&mut world);
    pointer_frame(&mut world, [122.5, 10.0], &[]);
    ui_paint_system(&mut world);
    let state = canvas(&world, entity);
    assert_eq!(state.hovered_node, Some(fresh_node));
    assert!(
        state
            .view()
            .live_node(fresh_node)
            .unwrap()
            .state()
            .pseudo_state
            .contains(acacia_ui_style::PseudoState::HOVER)
    );
    let fill = state.style(fresh_node).background_color;
    assert_eq!([fill.r, fill.g, fill.b, fill.a], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(state.identify(fresh_node), fresh);
    let work = take();
    assert!(
        !work.contains(&Work::Scaffold),
        "same-frame generation and hover dispatch must retain the mounted layout scaffold"
    );
}
