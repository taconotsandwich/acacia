// Which UI a frame of input reaches. Every window is routed on its own facts:
// its own pointers, at its own display scale, through the canvases mounted on
// it. So the reach of a pointer is bounded by the window it arrived on, and
// keys reach only the window the platform says it is typing into -- one window
// can neither hover, type into, nor dismiss another window's UI.

/// A field across the top of the canvas, asking for `shape` as the pointer
/// over it, with the rest of the canvas left empty.
fn routing_doc(shape: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
#f {{ width: 200px; height: 40px; cursor: {shape}; }}
</style></head><body><input id="f" type="text"></input></body></html>"#
    )
}

/// Where the field of [`routing_doc`] is, and where the canvas is empty. Both
/// windows are the same size, so both points mean the same thing on either.
const ON_FIELD: [f32; 2] = [20.0, 20.0];
const PAST_FIELD: [f32; 2] = [20.0, 80.0];

/// Report one frame in which `window`'s cursor sits at `position` holding
/// exactly `buttons`, and route it. Every other window keeps the pointer it
/// was already holding, the way retained platform frames do.
fn pointer_on(
    world: &mut World,
    window: acacia_window::WindowId,
    position: [f32; 2],
    buttons: &[&str],
) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(window, position, buttons);
    ui_input_system(world);
}

/// Press and release `window`'s pointer at `position`, which is what seats
/// focus in the field it lands on.
pub(in crate::systems) fn click_on(world: &mut World, window: acacia_window::WindowId, position: [f32; 2]) {
    pointer_on(world, window, position, &["LeftButton"]);
    pointer_on(world, window, position, &[]);
}

/// Report that `window` now holds keyboard focus and every other window has
/// lost it, the way a backend reports a focus change.
fn focus_window(world: &mut World, window: acacia_window::WindowId) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    for reported in [PRIMARY_WINDOW_ID, SECOND_WINDOW] {
        frames.ingest(&acacia_window::WindowEvent {
            id: reported,
            kind: acacia_window::WindowEventKind::Focused(reported == window),
        });
    }
}

/// Commit text to the window that reported it, with no pointer movement.
pub(in crate::systems) fn type_text(world: &mut World, window: acacia_window::WindowId, text: &str) {
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    window_text(
        world,
        window,
        acacia_window::WindowTextEvent::Committed(text.to_owned()),
    );
    ui_input_system(world);
}

/// Report exactly these held keys to one window, preserving the current frame.
pub(in crate::systems) fn window_keys(world: &mut World, window: acacia_window::WindowId, keys: &[&str]) {
    let Some(frames) = world.get_resource_mut::<acacia_window::WindowInputFrames>() else {
        return;
    };
    let desired: Vec<String> = keys.iter().map(|key| format!("Keyboard/{key}")).collect();
    let held: Vec<String> = frames
        .get(window)
        .into_iter()
        .flat_map(|frame| frame.keys_held())
        .map(str::to_owned)
        .collect();
    // A key already down is not reported again: a second press of a held key
    // is its auto-repeat.
    let releasing = held.iter().filter(|path| !desired.contains(path));
    let pressing = desired.iter().filter(|path| !held.contains(path));
    for (control_path, pressed) in releasing
        .map(|path| (path.clone(), false))
        .chain(pressing.map(|path| (path.clone(), true)))
    {
        frames.ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::KeyboardInput {
                control_path,
                pressed,
            },
        });
    }
}

fn window_text(
    world: &mut World,
    window: acacia_window::WindowId,
    event: acacia_window::WindowTextEvent,
) {
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::Text(event),
        });
}

/// The pointer shapes asked of each window so far, in order.
fn cursor_asks(world: &World) -> Vec<(acacia_window::WindowId, acacia_window::WindowCursorIcon)> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            acacia_window::WindowCommand::SetCursorIcon { id, icon } => Some((*id, *icon)),
            _ => None,
        })
        .collect()
}

/// Which windows have been asked to let an input method capture their keys.
fn text_input_asks(world: &World) -> Vec<(acacia_window::WindowId, bool)> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            acacia_window::WindowCommand::SetTextInputEnabled { id, enabled } => {
                Some((*id, *enabled))
            }
            _ => None,
        })
        .collect()
}

/// Forget everything the windows have been asked for, so the next frame is
/// read on its own.
fn forget_window_asks(world: &mut World) {
    world
        .resource_mut::<acacia_window::WindowCommands>()
        .queue
        .clear();
}

#[test]
fn a_canvas_is_hit_tested_with_the_pointer_of_the_window_it_is_mounted_on() {
    let (mut world, on_primary, on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));
    let first = node_index(&world, on_primary, "#f");
    let second = node_index(&world, on_second, "#f");

    pointer_on(&mut world, SECOND_WINDOW, PAST_FIELD, &[]);
    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    assert_eq!(canvas(&world, on_primary).hovered_node, Some(first));
    assert_ne!(
        canvas(&world, on_second).hovered_node,
        Some(second),
        "a pointer over one window's field is not over another window's"
    );

    pointer_on(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &[]);
    pointer_on(&mut world, SECOND_WINDOW, ON_FIELD, &[]);
    assert_eq!(canvas(&world, on_second).hovered_node, Some(second));
    assert_ne!(
        canvas(&world, on_primary).hovered_node,
        Some(first),
        "and the same pointer position on the other window says nothing about this one"
    );
}

#[test]
fn a_window_that_has_reported_no_input_holds_no_pointer_at_its_origin() {
    let (mut world, on_primary, on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));

    // Only the primary window reports a pointer. The second window's field
    // covers its own origin, which is where a pointer invented for a window
    // that reported none would land.
    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    assert!(canvas(&world, on_primary).hovered_node.is_some());
    assert_eq!(
        canvas(&world, on_second).hovered_node,
        None,
        "a window nothing has been reported for has no pointer, not one resting at its origin"
    );
}

#[test]
fn a_press_on_one_window_leaves_what_another_window_has_focused_alone() {
    let (mut world, on_primary, on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));
    let first = node_index(&world, on_primary, "#f");
    let second = node_index(&world, on_second, "#f");

    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    assert_eq!(canvas(&world, on_primary).focused_node, Some(first));
    assert_eq!(
        canvas(&world, on_second).focused_node,
        Some(second),
        "each window's own pointer seats focus in the field it pressed"
    );

    pointer_on(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &["LeftButton"]);
    assert_eq!(
        canvas(&world, on_primary).focused_node,
        Some(first),
        "a press on empty space leaves the field focused, as Slint's does"
    );
    assert_eq!(
        canvas(&world, on_second).focused_node,
        Some(second),
        "and moves nothing on any other window"
    );
}

#[test]
fn typing_reaches_only_the_window_the_platform_is_typing_into() {
    let (mut world, on_primary, on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));
    let first = node_index(&world, on_primary, "#f");
    let second = node_index(&world, on_second, "#f");
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);

    focus_window(&mut world, SECOND_WINDOW);
    type_text(&mut world, SECOND_WINDOW, "b");
    assert_eq!(field_text(&world, on_second, second), "b");
    assert_eq!(
        field_text(&world, on_primary, first),
        "",
        "a field focused on a window nobody is typing into takes no keys"
    );

    focus_window(&mut world, PRIMARY_WINDOW_ID);
    type_text(&mut world, PRIMARY_WINDOW_ID, "a");
    assert_eq!(
        field_text(&world, on_primary, first),
        "a",
        "the keys follow the focus the platform reports"
    );
    assert_eq!(
        field_text(&world, on_second, second),
        "b",
        "and the field they left keeps what it holds"
    );
}

#[test]
fn each_window_is_told_its_own_pointer_shape_and_its_own_text_input() {
    let (mut world, _on_primary, on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));
    let second = node_index(&world, on_second, "#f");
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    assert_eq!(canvas(&world, on_second).focused_node, Some(second));
    assert_eq!(
        text_input_asks(&world),
        vec![(SECOND_WINDOW, true)],
        "only the window holding the focused field is asked to capture keys for it"
    );

    forget_window_asks(&mut world);
    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);

    assert_eq!(
        cursor_asks(&world),
        vec![
            (PRIMARY_WINDOW_ID, acacia_window::WindowCursorIcon::Text),
            (SECOND_WINDOW, acacia_window::WindowCursorIcon::Grab),
        ],
        "each window takes the shape its own pointer is over, not the shape the last window stated"
    );
    assert_eq!(
        text_input_asks(&world),
        vec![],
        "and a window already capturing keys is not asked again"
    );
}

#[test]
fn the_canvas_drawn_on_top_states_the_windows_pointer() {
    let (mut world, _on_primary, _on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));
    // A second canvas on the primary window, covering the same place and drawn
    // under the first one. It is mounted last, so the order it is drawn in is
    // the only thing that can put the shape it asks for behind the other's.
    mount_routed_canvas(&mut world, &routing_doc("crosshair"), PRIMARY_WINDOW_ID, -1);
    settle_documents(&mut world);

    forget_window_asks(&mut world);
    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    assert_eq!(
        cursor_asks(&world),
        vec![(PRIMARY_WINDOW_ID, acacia_window::WindowCursorIcon::Text)],
        "the window takes the shape of the canvas drawn over the other, not of the one underneath"
    );
}
