use super::*;
use {
    acacia_ui_draw::test_support::retained_collections::MARKUP,
    acacia_ui_draw::test_support::retained_collections::collection,
    acacia_ui_draw::test_support::retained_collections::fixture_with,
    acacia_ui_draw::test_support::retained_collections::item,
    acacia_ui_draw::test_support::retained_collections::record,
    acacia_ui_draw::test_support::retained_collections::settle,
    acacia_ui_draw::test_support::retained_collections::state_mut,
};

#[test]
fn retired_copy_reactivation_restores_style_and_input_after_an_empty_frame() {
    let markup = MARKUP
        .replace(
            "<div id=\"bar\"",
            "<button id=\"bar\" data-action=\"activate\"",
        )
        .replace("</div></ui-template>", "</button></ui-template>")
        .replace("width:1px;", "width:24px;")
        .replace(".bar:nth-child(even) { border-top-width:1px; }", "")
        .replace(".bar + .bar { color:green; }", "");
    let (mut world, entity) = fixture_with(&markup, 1);
    let retired = item(&canvas(&world, entity), 0);
    let node = canvas(&world, entity).resolve(retired).unwrap();
    let layout = canvas(&world, entity).nodes[node as usize].taffy_node;
    acacia_ui_mount::replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![],
    )
    .unwrap();
    settle(&mut world);
    assert_eq!(
        canvas(&world, entity).style(node).display,
        acacia_ui_style::Display::None,
        "the free copy has settled its closed visibility gate"
    );
    take();
    acacia_ui_mount::replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![record(1)],
    )
    .unwrap();
    let fresh = item(&canvas(&world, entity), 1);
    assert_eq!(canvas(&world, entity).resolve(fresh), Ok(node));
    assert_eq!(
        canvas(&world, entity).resolve(retired),
        Err(acacia_ui_mount::UiHandleRefusal::Stale)
    );
    settle(&mut world);
    let work = take();
    assert_eq!(
        work.iter()
            .filter(|event| **event == Work::Style(node))
            .count(),
        1,
        "reactivation must resolve the retired copy's visibility gate"
    );
    assert!(
        !work
            .iter()
            .any(|event| matches!(event, Work::LayoutNode(_) | Work::Scaffold))
    );
    let state = canvas(&world, entity);
    assert_eq!(state.nodes[node as usize].taffy_node, layout);
    assert_ne!(state.style(node).display, acacia_ui_style::Display::None);
    let rect = acacia_ui_mount::presentation_element_rect(&world, &state, fresh).unwrap();
    assert!(rect.width.get() > 0.0 && rect.height.get() > 0.0);
    let point = [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ];
    drop(state);
    pointer_frame(&mut world, point, &[]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(node));
    pointer_frame(&mut world, point, &["LeftButton"]);
    pointer_frame(&mut world, point, &[]);
    assert!(
        world
            .resource::<UiActionStream>()
            .current_frame_actions()
            .iter()
            .any(|record| record.node == node
                && record.event.what() == (UiEventId::Command, UiEventPhase::End))
    );
    assert_eq!(canvas(&world, entity).identify(node), fresh);
}
