


#[test]
pub(crate) fn native_toggle_click_flips_checked_state() {
    crate::test_support::native_toggle_click_flips_checked_state();
}

#[test]
pub(crate) fn native_disabled_toggle_ignores_click() {
    crate::test_support::native_disabled_toggle_ignores_click();
}

#[test]
fn disabled_control_descendant_is_inert_and_does_not_steal_focus() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 80px; height: 24px; }
#b { width: 80px; height: 24px; }
#inner { width: 80px; height: 24px; }
</style></head><body><input id="f"></input><button id="b" disabled="true"><span id="inner">No</span></button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let input = node_index(&world, entity, "#f");

    pointer_frame(&mut world, [20.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    // The stream never drains; read forward from here instead.
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();

    pointer_frame(&mut world, [100.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [100.0, 12.0], &[]);

    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(input),
        "a disabled subtree must not mutate focus"
    );
    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .filter(|record| record.event.sequence >= cursor)
            .all(|record| !matches!(
                record.event.what(),
                (UiEventId::Press, UiEventPhase::Start) | (UiEventId::Press, UiEventPhase::End) | (UiEventId::Click, UiEventPhase::End)
            )),
        "a disabled subtree must not dispatch activation pointer actions"
    );
}

#[test]
pub(crate) fn native_checked_toggle_restyles_with_checked_rule() {
    crate::test_support::native_checked_toggle_restyles_with_checked_rule();
}

