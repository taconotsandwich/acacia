/// Run the parts of a frame an interaction depends on, in schedule order:
/// EarlyUpdate routes input, then LateUpdate re-resolves the styles and
/// transitions the interaction dirtied.
pub(in crate::systems) fn interaction_frame(world: &mut World) {
    ui_input_system(world);
    ui_style_resolution_system(world);
    ui_transition_system(world);
}

pub(in crate::systems) fn pointer_frame(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    drive_window_pointer(world, position, buttons);
    interaction_frame(world);
}

pub(in crate::systems) fn type_frame(world: &mut World, position: [f32; 2], typed: &str) {
    drive_window_pointer(world, position, &[]);
    window_text(
        world,
        PRIMARY_WINDOW_ID,
        acacia_window::WindowTextEvent::Committed(typed.to_owned()),
    );
    interaction_frame(world);
}

pub(in crate::systems) fn key_frame(world: &mut World, position: [f32; 2], keys: &[&str]) {
    drive_window_pointer(world, position, &[]);
    window_keys(world, PRIMARY_WINDOW_ID, keys);
    interaction_frame(world);
}

#[test]
pub(in crate::systems) fn native_toggle_click_flips_checked_state() {
    let (mut world, entity) = input_canvas(TOGGLE_DOC, 200, 200);
    let t = node_index(&world, entity, "#t");
    assert!(!canvas(&world, entity).is_checked(t));

    // A click is press then release on the same node.
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        canvas(&world, entity).is_checked(t),
        "click should flip the toggle on"
    );
    assert!(
        canvas(&world, entity).nodes[t as usize]
            .dirty
            .contains(DirtyFlags::PAINT_DIRTY),
        "flipping the toggle should repaint it"
    );

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        !canvas(&world, entity).is_checked(t),
        "a second click should flip the toggle back off"
    );
}

#[test]
pub(in crate::systems) fn native_disabled_toggle_ignores_click() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><toggle id="t" disabled="true"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let t = node_index(&world, entity, "#t");

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        !canvas(&world, entity).is_checked(t),
        "a disabled toggle must not respond to clicks"
    );
    assert!(
        world
            .resource::<UiActionStream>()
            .iter()
            .all(|record| !matches!(
                record.event.what(),
                (UiEventId::Press, UiEventPhase::Start) | (UiEventId::Press, UiEventPhase::End) | (UiEventId::Click, UiEventPhase::End)
            )),
        "a disabled toggle must not dispatch activation pointer actions"
    );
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
    let cursor = world.resource::<UiActionStream>().next_cursor();

    pointer_frame(&mut world, [100.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [100.0, 12.0], &[]);

    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(input),
        "a disabled subtree must not mutate focus"
    );
    assert!(
        world
            .resource::<UiActionStream>()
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
pub(in crate::systems) fn native_checked_toggle_restyles_with_checked_rule() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
#t:checked { background-color: red; }
</style></head><body><toggle id="t"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let t = node_index(&world, entity, "#t");

    // Unchecked: the `:checked` rule does not apply, so the toggle keeps its
    // default (transparent) background.
    assert!(
        canvas(&world, entity).nodes[t as usize]
            .computed_style
            .background_color
            .a
            < 0.01,
        "unchecked toggle should not carry the :checked background"
    );

    // The input pass flips `checked` and the frame's style pass re-resolves the
    // newly dirty node, so the `:checked` rule is visible in this same frame.
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(canvas(&world, entity).is_checked(t));
    let bg = canvas(&world, entity).nodes[t as usize]
        .computed_style
        .background_color;
    assert!(
        (bg.r - 1.0).abs() < 0.01 && bg.a > 0.99,
        "checked toggle should restyle to the :checked red background, got {bg:?}"
    );

    // Unchecking restyles back to the default (transparent) background.
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(!canvas(&world, entity).is_checked(t));
    assert!(
        canvas(&world, entity).nodes[t as usize]
            .computed_style
            .background_color
            .a
            < 0.01,
        "unchecking should drop the :checked background"
    );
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

#[test]
fn visibility_hidden_element_is_not_hit_testable() {
    let base = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 100px; height: 100px; __VIS__ }
</style></head><body><div id="a"></div></body></html>"#;

    // Visible: a point over #a hits #a.
    let visible = base.replace("__VIS__", "");
    let (world, entity) = input_canvas(&visible, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visible element should be hit"
    );

    // Hidden: the same point no longer hits #a; it falls through to an
    // ancestor, matching CSS `visibility: hidden` non-interactivity.
    let hidden = base.replace("__VIS__", "visibility: hidden;");
    let (world, entity) = input_canvas(&hidden, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visibility:hidden element must not be hit"
    );
}
