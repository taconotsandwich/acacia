// -----------------------------------------------------------------------
// Authored cursor policies.
//
// What the pointer looks like is the author's to state and the window's to
// draw. These cover which element answers for the pointer, how an authored
// shape reaches the window, and how rarely the window is told about it.
// -----------------------------------------------------------------------

/// A canvas whose left half asks for the hand and whose right half says
/// nothing, with a nested element that overrides what it inherits.
const CURSOR_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#link { position: absolute; left: 0; top: 0; width: 80px; height: 80px; cursor: pointer; }
#inside { position: absolute; left: 0; top: 40px; width: 40px; height: 40px; }
#field { position: absolute; left: 0; top: 100px; width: 80px; height: 40px; cursor: text; }
#plain { position: absolute; left: 100px; top: 0; width: 80px; height: 80px; }
</style></head><body><div id="link"><div id="inside"></div></div><div id="field"></div><div id="plain"></div></body></html>"#;

/// Route one frame with the cursor at `position`, holding the primary button
/// or not.
fn cursor_frame(world: &mut World, position: [f32; 2], held: bool) {
    let buttons: &[&str] = if held { &["LeftButton"] } else { &[] };
    drive_window_pointer(world, position, buttons);
    route_frame(world);
}

/// The shapes asked of the primary window so far, in order.
fn cursor_commands(world: &World) -> Vec<acacia_window::WindowCursorIcon> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            acacia_window::WindowCommand::SetCursorIcon { icon, .. } => Some(*icon),
            _ => None,
        })
        .collect()
}

/// Apply what the window was last asked for and forget the asking, the way a
/// backend does between frames, so the next frame reconciles against a window
/// that already caught up.
fn settle_window(world: &mut World) {
    let commands = std::mem::take(
        &mut world
            .resource_mut::<acacia_window::WindowCommands>()
            .queue,
    );
    let state = world.resource_mut::<WindowState>();
    for command in &commands {
        state.record_pointer_command(command);
    }
}

#[test]
fn a_pointer_over_an_element_takes_the_shape_it_asks_for() {
    let (mut world, _entity) = input_canvas(CURSOR_DOC, 200, 200);

    cursor_frame(&mut world, [40.0, 20.0], false);

    assert_eq!(
        cursor_commands(&world),
        vec![acacia_window::WindowCursorIcon::Pointer],
        "the element under the pointer states the window's cursor"
    );
}

#[test]
fn a_pointer_that_leaves_puts_the_shape_back() {
    let (mut world, _entity) = input_canvas(CURSOR_DOC, 200, 200);

    cursor_frame(&mut world, [40.0, 20.0], false);
    settle_window(&mut world);
    cursor_frame(&mut world, [140.0, 20.0], false);

    assert_eq!(
        cursor_commands(&world),
        vec![acacia_window::WindowCursorIcon::Default],
        "leaving the element that asked for a shape restores the platform one"
    );
}

#[test]
fn a_shape_the_window_already_holds_is_not_asked_for_again() {
    let (mut world, _entity) = input_canvas(CURSOR_DOC, 200, 200);

    cursor_frame(&mut world, [40.0, 20.0], false);
    settle_window(&mut world);
    cursor_frame(&mut world, [50.0, 30.0], false);

    assert!(
        cursor_commands(&world).is_empty(),
        "a window is told what to become, not told again what it already is"
    );
}

#[test]
fn an_element_over_nothing_authored_keeps_the_platform_pointer() {
    let (mut world, _entity) = input_canvas(CURSOR_DOC, 200, 200);

    cursor_frame(&mut world, [140.0, 20.0], false);

    assert!(
        cursor_commands(&world).is_empty(),
        "an element that states no cursor leaves the window as it was"
    );
}

#[test]
fn a_cursor_reaches_the_children_of_the_element_that_asked_for_it() {
    let (mut world, _entity) = input_canvas(CURSOR_DOC, 200, 200);

    cursor_frame(&mut world, [20.0, 60.0], false);

    assert_eq!(
        cursor_commands(&world),
        vec![acacia_window::WindowCursorIcon::Pointer],
        "cursor inherits, so a child of a hand-cursor element shows the hand"
    );
}

#[test]
fn a_held_pointer_keeps_the_shape_of_what_it_pressed() {
    let (mut world, _entity) = input_canvas(CURSOR_DOC, 200, 200);

    cursor_frame(&mut world, [40.0, 20.0], true);
    settle_window(&mut world);
    cursor_frame(&mut world, [140.0, 20.0], true);

    assert!(
        cursor_commands(&world).is_empty(),
        "a pointer dragged off the element it pressed keeps that element's shape"
    );
}

#[test]
fn an_authored_cursor_of_none_hides_the_pointer() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#hidden { position: absolute; left: 0; top: 0; width: 80px; height: 80px; cursor: none; }
</style></head><body><div id="hidden"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    cursor_frame(&mut world, [40.0, 40.0], false);

    assert_eq!(
        cursor_commands(&world),
        vec![acacia_window::WindowCursorIcon::Hidden],
        "`cursor: none` is a decision about the pointer like any other"
    );
}

#[test]
fn every_authored_shape_reaches_the_window_as_its_own() {
    let shapes = [
        ("default", acacia_window::WindowCursorIcon::Default),
        ("pointer", acacia_window::WindowCursorIcon::Pointer),
        ("text", acacia_window::WindowCursorIcon::Text),
        ("crosshair", acacia_window::WindowCursorIcon::Crosshair),
        ("move", acacia_window::WindowCursorIcon::Move),
        ("grab", acacia_window::WindowCursorIcon::Grab),
        ("grabbing", acacia_window::WindowCursorIcon::Grabbing),
        ("not-allowed", acacia_window::WindowCursorIcon::NotAllowed),
        ("wait", acacia_window::WindowCursorIcon::Wait),
        ("progress", acacia_window::WindowCursorIcon::Progress),
        ("help", acacia_window::WindowCursorIcon::Help),
        ("ew-resize", acacia_window::WindowCursorIcon::EwResize),
        ("ns-resize", acacia_window::WindowCursorIcon::NsResize),
        ("nesw-resize", acacia_window::WindowCursorIcon::NeswResize),
        ("nwse-resize", acacia_window::WindowCursorIcon::NwseResize),
        ("col-resize", acacia_window::WindowCursorIcon::ColResize),
        ("row-resize", acacia_window::WindowCursorIcon::RowResize),
        ("none", acacia_window::WindowCursorIcon::Hidden),
    ];
    for (authored, expected) in shapes {
        let doc = format!(
            r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#shape {{ position: absolute; left: 0; top: 0; width: 80px; height: 80px; cursor: {authored}; }}
</style></head><body><div id="shape"></div></body></html>"#
        );
        let (mut world, _entity) = input_canvas(&doc, 200, 200);
        cursor_frame(&mut world, [40.0, 40.0], false);
        if expected == acacia_window::WindowCursorIcon::Default {
            assert!(
                cursor_commands(&world).is_empty(),
                "`cursor: {authored}` is what the window already holds"
            );
            continue;
        }
        assert_eq!(
            cursor_commands(&world),
            vec![expected],
            "`cursor: {authored}` must reach the window as its own shape"
        );
    }
}

#[test]
fn a_focused_input_and_a_hovered_shape_are_asked_for_together() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#f { position: absolute; left: 0; top: 0; width: 160px; height: 28px; cursor: text; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    cursor_frame(&mut world, [80.0, 14.0], true);

    let commands: Vec<_> = world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetCursorIcon { .. }
                    | acacia_window::WindowCommand::SetTextInputEnabled { .. }
            )
        })
        .cloned()
        .collect();
    assert_eq!(
        commands,
        vec![
            acacia_window::WindowCommand::SetTextInputEnabled {
                id: PRIMARY_WINDOW_ID,
                enabled: true,
            },
            acacia_window::WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: acacia_window::WindowCursorIcon::Text,
            },
        ],
        "both of the frame's answers for the window reach it, text first"
    );
}
