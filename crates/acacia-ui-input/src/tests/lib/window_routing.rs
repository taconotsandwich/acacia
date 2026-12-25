// Which UI a frame of input reaches. Every window is routed on its own facts:
// its own pointers, at its own display scale, through the canvases mounted on
// it. So the reach of a pointer is bounded by the window it arrived on, and
// keys reach only the window the platform says it is typing into -- one window
// can neither hover, type into, nor dismiss another window's UI.

/// A field across the top of the canvas, asking for `shape` as the pointer
/// over it, with the rest of the canvas left empty.
fn routing_doc(shape: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
#f {{ width: 200px; height: 40px; cursor: {shape}; }}
</style></head><body><input id="f" type="text"></input></body></html>"#
    )
}

/// Where the field of [`routing_doc`] is, and where the canvas is empty. Both
/// windows are the same size, so both points mean the same thing on either.
const ON_FIELD: [f32; 2] = [20.0, 20.0];
const PAST_FIELD: [f32; 2] = [20.0, 80.0];

/// Report that `window` now holds keyboard focus and every other window has
/// lost it, the way a backend reports a focus change.
fn focus_window(world: &mut World, window: acacia_window::WindowId) {
    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    for reported in [PRIMARY_WINDOW_ID, SECOND_WINDOW] {
        frames.ingest(&acacia_window::WindowEvent {
            id: reported,
            kind: acacia_window::WindowEventKind::Focused(reported == window),
        });
    }
}

/// The pointer shapes asked of each window so far, in order.
fn cursor_asks(world: &World) -> Vec<(acacia_window::WindowId, acacia_window::CursorIcon)> {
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
        None,
        "a primary press on empty space blurs focus on that window"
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
            (PRIMARY_WINDOW_ID, acacia_window::CursorIcon::Text),
            (SECOND_WINDOW, acacia_window::CursorIcon::Grab),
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
        vec![(PRIMARY_WINDOW_ID, acacia_window::CursorIcon::Text)],
        "the window takes the shape of the canvas drawn over the other, not of the one underneath"
    );
}

#[test]
fn pointer_capture_releases_when_canvas_retargets_to_another_window() {
    let (mut world, on_primary, _on_second) =
        two_window_input_world(&routing_doc("text"), &routing_doc("grab"));
    let field = node_index(&world, on_primary, "#f");

    pointer_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    assert_eq!(
        held_on(&world, PRIMARY_WINDOW_ID),
        vec![(on_primary, field)],
        "pressing on primary window captures on_primary"
    );

    // Retarget on_primary while the pointer button is still held down on PRIMARY_WINDOW_ID.
    {
        let mut store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(on_primary).unwrap();
        state.target_window = SECOND_WINDOW;
        state.sort_order = acacia_app::SortOrder::new(1);
    }
    settle_documents(&mut world);
    pointer_on(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &["LeftButton"]);

    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "retargeted canvas must not retain pointer capture on the window it left"
    );
    assert!(
        held_on(&world, SECOND_WINDOW).is_empty(),
        "moving windows must not fabricate a capture on the destination window either"
    );

    pointer_on(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &[]);
    pointer_on(&mut world, SECOND_WINDOW, ON_FIELD, &["LeftButton"]);
    assert_eq!(
        held_on(&world, SECOND_WINDOW),
        vec![(on_primary, field)],
        "after retargeting, pressing on the destination window captures cleanly"
    );
}

#[test]
fn modal_and_menu_popups_stay_isolated_to_their_own_window() {
    let (mut world, on_primary, on_second) = two_window_input_world(MODAL_DOC, MODAL_DOC);
    let opener_primary = node_index(&world, on_primary, "#opener");
    let opener_second = node_index(&world, on_second, "#opener");

    let dialog = raise(
        &mut world,
        on_primary,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );
    let menu = raise(&mut world, on_second, "#menu", "#field", UIPopupBehavior::menu());

    // Primary's modal blocks hover behind it on primary, never on secondary.
    pointer_on(&mut world, PRIMARY_WINDOW_ID, [30.0, 10.0], &[]);
    assert_eq!(canvas(&world, on_primary).hovered_node, None);
    pointer_on(&mut world, SECOND_WINDOW, [30.0, 10.0], &[]);
    assert_eq!(
        canvas(&world, on_second).hovered_node,
        Some(opener_second),
        "primary window modal must not block hover on secondary window"
    );

    // Pressing away on secondary dismisses only secondary's menu, leaving primary's modal intact.
    click_on(&mut world, SECOND_WINDOW, [150.0, 90.0]);
    assert!(
        !up(&world, on_second, menu),
        "pressing away on secondary closes secondary menu"
    );
    assert!(
        up(&world, on_primary, dialog),
        "secondary press must not dismiss primary modal"
    );

    // Re-raise menu on secondary, then press Escape on primary: only primary modal closes.
    let menu_again = raise(&mut world, on_second, "#menu", "#field", UIPopupBehavior::menu());
    focus_window(&mut world, PRIMARY_WINDOW_ID);
    step_ui_input(&mut world);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["Escape"]);
    step_ui_input(&mut world);
    assert!(!up(&world, on_primary, dialog));
    assert!(
        up(&world, on_second, menu_again),
        "Escape on primary must not close secondary menu"
    );
    pointer_on(&mut world, PRIMARY_WINDOW_ID, [30.0, 10.0], &[]);
    assert_eq!(canvas(&world, on_primary).hovered_node, Some(opener_primary));
}

#[test]
fn wheel_scroll_remains_isolated_per_window() {
    let scroll_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#v { width: 100px; height: 50px; overflow-y: scroll; }
#c { width: 100px; height: 400px; }
</style></head><body><div id="v"><div id="c"></div></div></body></html>"#;
    let (mut world, on_primary, on_second) = two_window_input_world(scroll_doc, scroll_doc);

    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(SECOND_WINDOW, [25.0, 25.0], &[]);
    frames.drive_wheel(
        SECOND_WINDOW,
        acacia_window::WindowWheel {
            unit: acacia_window::WindowWheelUnit::Pixels,
            phase: acacia_window::WindowWheelPhase::Cancelled,
            delta: [0.0, -40.0],
        },
    );
    step_ui_input(&mut world);

    assert_eq!(offset_of(&world, on_second, "#v"), [0.0, 40.0]);
    assert_eq!(
        offset_of(&world, on_primary, "#v"),
        [0.0, 0.0],
        "scrolling on secondary window must not move primary window scroll container"
    );
}
