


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

#[test]
fn post_input_checked_transition_paints_its_start_value_without_a_jump() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; background-color: transparent; transition: background-color 1s linear; }
#t:checked { background-color: red; }
</style></head><body><toggle id="t"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let toggle = node_index(&world, entity, "#t");

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);

    {
        let state = canvas(&world, entity);
        let background = state.nodes[toggle as usize].computed_style.background_color;
        assert!(
            background.a < 0.01,
            "a newly detected transition must paint its start value in the interaction frame, got {background:?}"
        );
        assert!(
            state.transitions.contains_key(&toggle),
            "the checked transition should remain active for subsequent frames"
        );
    }

    let mut empty_nodes = Vec::new();
    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap();
    tick_transitions_for_canvas(state, 0.5, &mut empty_nodes);
    let halfway = state.nodes[toggle as usize].computed_style.background_color;
    assert!(
        (halfway.r - 0.5).abs() < 0.02 && (halfway.a - 0.5).abs() < 0.02,
        "the transition should advance smoothly from its start on the next tick, got {halfway:?}"
    );
}
