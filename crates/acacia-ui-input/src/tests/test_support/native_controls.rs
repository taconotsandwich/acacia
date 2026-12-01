/// Run the parts of a frame an interaction depends on, in schedule order:
/// EarlyUpdate routes input, then LateUpdate re-resolves the styles and
/// transitions the interaction dirtied.
pub fn interaction_frame(world: &mut World) {
    ui_input_system(world);
    ui_style_resolution_system(world);
    ui_transition_system(world);
}

pub fn pointer_frame(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    drive_window_pointer(world, position, buttons);
    interaction_frame(world);
}

pub fn type_frame(world: &mut World, position: [f32; 2], typed: &str) {
    drive_window_pointer(world, position, &[]);
    window_text(
        world,
        PRIMARY_WINDOW_ID,
        acacia_window::WindowTextEvent::Committed(typed.to_owned()),
    );
    interaction_frame(world);
}

pub fn key_frame(world: &mut World, position: [f32; 2], keys: &[&str]) {
    drive_window_pointer(world, position, &[]);
    window_keys(world, PRIMARY_WINDOW_ID, keys);
    interaction_frame(world);
}

pub fn native_toggle_click_flips_checked_state() {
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

pub fn native_disabled_toggle_ignores_click() {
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
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .all(|record| !matches!(
                record.event.what(),
                (UiEventId::Press, UiEventPhase::Start) | (UiEventId::Press, UiEventPhase::End) | (UiEventId::Click, UiEventPhase::End)
            )),
        "a disabled toggle must not dispatch activation pointer actions"
    );
}

pub fn native_checked_toggle_restyles_with_checked_rule() {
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
