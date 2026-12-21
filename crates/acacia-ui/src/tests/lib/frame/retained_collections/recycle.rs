use super::*;
use acacia_ui_mount::UIActionQueueExt;
use {
    acacia_ui_draw::test_support::retained_collections::MARKUP,
    acacia_ui_draw::test_support::retained_collections::collection,
    acacia_ui_draw::test_support::retained_collections::fixture_with,
    acacia_ui_draw::test_support::retained_collections::item,
    acacia_ui_draw::test_support::retained_collections::record,
    acacia_ui_draw::test_support::retained_collections::settle,
};

#[test]
fn repopulated_item_restores_style_and_input_after_an_empty_frame() {
    let markup = MARKUP
        .replace("<div id=\"bar\"", "<button id=\"bar\" command=\"--activate\"")
        .replace("</div></template>", "</button></template>")
        .replace("width:1px;", "width:24px;")
        .replace(".bar:nth-child(even) { border-top-width:1px; }", "")
        .replace(".bar + .bar { color:green; }", "");
    let (mut world, entity) = fixture_with(&markup, 1);
    let retired = item(&world, &canvas(&world, entity), 0);
    let old_node = canvas(&world, entity).resolve(&world, retired).unwrap();
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![]).unwrap();
    });
    settle(&mut world);
    assert!(
        !world.is_alive(old_node),
        "the removed record's ECS entity is despawned"
    );
    assert_eq!(
        canvas(&world, entity).resolve(&world, retired),
        Err(acacia_ui_mount::UIHandleRefusal::Stale)
    );
    take();
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![record(1)]).unwrap();
    });
    let fresh = item(&world, &canvas(&world, entity), 1);
    let fresh_node = canvas(&world, entity).resolve(&world, fresh).unwrap();
    assert_ne!(fresh_node, old_node, "the incoming record spawns a fresh ECS entity");
    assert_eq!(
        canvas(&world, entity).resolve(&world, retired),
        Err(acacia_ui_mount::UIHandleRefusal::Stale)
    );
    settle(&mut world);
    let work = take();
    assert_eq!(
        work.iter().filter(|event| **event == Work::Style(fresh_node)).count(),
        1,
        "repopulating must resolve the incoming entity's style"
    );
    assert!(
        !work.contains(&Work::Scaffold),
        "repopulating after an empty frame must retain the mounted layout scaffold"
    );
    let point = {
        let state = canvas(&world, entity);
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        assert!(views.tree(&state).taffy_node(fresh_node).is_some());
        assert_ne!(state.style(&world, fresh_node).display, acacia_ui_style::Display::None);
        let rect = acacia_ui_mount::presentation_element_rect(&world, &state, fresh).unwrap();
        assert!(rect.width.get() > 0.0 && rect.height.get() > 0.0);
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    pointer_frame(&mut world, point, &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(fresh_node));
    pointer_frame(&mut world, point, &["LeftButton"]);
    pointer_frame(&mut world, point, &[]);
    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .any(|record| record.node == fresh_node && record.event.what() == (UIEventId::Command, UIEventPhase::End))
    );
    assert_eq!(canvas(&world, entity).identify(fresh_node), fresh);
}
