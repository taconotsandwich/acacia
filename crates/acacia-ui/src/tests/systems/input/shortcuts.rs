// Keys that stand for a command. An element writes the chord beside the
// `data-action` it already names, and pressing the chord publishes the same
// command a press on the element publishes -- decided by what the modal scope
// that is up allows, by whether the element focus is on wanted the keys, and
// by how near focus the chord was written.

/// Three chords on a row of boxes: one accelerated, one bare, and one naming a
/// modifier this build has no key for, which is therefore no chord at all.
const COMMAND_PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#save { width: 60px; height: 40px; }
#quit { width: 60px; height: 40px; }
#odd { width: 60px; height: 40px; }
</style></head><body><div id="save" data-action="save" data-shortcut="ctrl+KeyS"></div><div id="quit" data-action="quit" data-shortcut="Escape"></div><div id="odd" data-action="odd" data-shortcut="meta+KeyS"></div></body></html>"#;

/// The same chord written twice, once around the other, with somewhere else to
/// put focus so neither is near it.
const NESTED_COMMANDS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#outer { width: 200px; height: 40px; }
#inner { width: 200px; height: 40px; }
#elsewhere { width: 200px; height: 40px; }
</style></head><body><div id="outer" data-action="outer" data-shortcut="ctrl+KeyS"><div id="inner" focusable data-action="inner" data-shortcut="ctrl+KeyS"></div></div><div id="elsewhere" focusable></div></body></html>"#;

/// A dialog that is up from the start over a page that still has chords of its
/// own: one the dialog also names, and one only the page names.
const MODAL_COMMANDS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#alone { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; }
#ok { width: 200px; height: 40px; }
</style></head><body><div id="page" data-action="page" data-shortcut="ctrl+KeyS"></div><div id="alone" data-action="alone" data-shortcut="ctrl+KeyP"></div><div id="dialog" focus-scope="modal"><div id="ok" focusable data-action="ok" data-shortcut="ctrl+KeyS"></div></div></body></html>"#;

/// A field beside a bare-letter chord, so the same key is both something typed
/// and something asked for.
const TYPED_KEYS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#entry { width: 70px; height: 40px; }
#letter { width: 70px; height: 40px; }
</style></head><body><input id="entry" type="text" value="ab"></input><div id="letter" data-action="letter" data-shortcut="KeyS"></div></body></html>"#;

/// A slider beside an arrow-key chord, so the same key is both a step and
/// something asked for.
const STEPPED_KEYS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#dial { width: 70px; height: 40px; }
#stepper { width: 70px; height: 40px; }
</style></head><body><slider id="dial" min="0" max="10" value="5"></slider><div id="stepper" data-action="stepper" data-shortcut="arrowright"></div></body></html>"#;

/// A button turned off next to one that is not, and a toggle a chord flips.
const OFF_COMMANDS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#off { width: 60px; height: 40px; }
#on { width: 60px; height: 40px; }
#flip { width: 60px; height: 40px; }
</style></head><body><button id="off" disabled data-action="off" data-shortcut="ctrl+KeyS"></button><button id="on" data-action="on" data-shortcut="ctrl+KeyD"></button><toggle id="flip" data-shortcut="ctrl+KeyT"></toggle></body></html>"#;

/// Where the elements of the pages above sit.
const AT_INNER: [f32; 2] = [100.0, 20.0];
const AT_ELSEWHERE: [f32; 2] = [100.0, 60.0];
const AT_ENTRY: [f32; 2] = [35.0, 20.0];
const AT_DIAL: [f32; 2] = [35.0, 20.0];

/// Every command this frame published: which canvas and element it names, and
/// which authored action it stands for.
fn commands(world: &World) -> Vec<(acacia_core::Entity, u32, acacia_ui_api::UiActionId)> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Command, UiEventPhase::End))
        .map(|record| {
            let acacia_ui_api::UiActionPayloadData::Command(command) = record
                .event
                .payload
                .data()
                .expect("a published command should decode")
            else {
                panic!("a command must carry a command payload");
            };
            (record.canvas, record.node, command.action)
        })
        .collect()
}

/// The command this frame published, when it published exactly one.
fn command_action(world: &World) -> Option<acacia_ui_api::UiActionId> {
    let published = commands(world);
    assert!(
        published.len() <= 1,
        "one press should mean at most one command, not {published:?}"
    );
    published.first().map(|&(_, _, action)| action)
}

/// Commit `text` and hold `key` down on the same frame, the way a field being
/// typed into reports both at once: the key's text first, then the key.
fn key_and_text(world: &mut World, key: &str, text: &str) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, AWAY_FROM_EVERYTHING, &[]);
    window_text(
        world,
        PRIMARY_WINDOW_ID,
        acacia_window::WindowTextEvent::Committed(text.to_owned()),
    );
    window_keys(world, PRIMARY_WINDOW_ID, &[key]);
    route_frame(world);
}

#[test]
pub(in crate::systems) fn a_chord_stands_for_the_command_the_element_named() {
    let (mut world, canvas) = navigation_world(COMMAND_PAGE);
    let save = node_index(&world, canvas, "#save");

    hold_keys(&mut world, &["ControlLeft"]);
    assert_eq!(
        commands(&world),
        Vec::new(),
        "a modifier on its own is not a chord"
    );

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, save, acacia_ui_api::UiActionId::from_name("save"))],
        "the chord should publish the command its element names"
    );
}

#[test]
fn a_chord_holds_for_the_frame_the_key_went_down_and_no_longer() {
    let (mut world, _) = navigation_world(COMMAND_PAGE);

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert!(
        command_action(&world).is_some(),
        "the frame the key went down should publish the command"
    );

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        command_action(&world),
        None,
        "a key that never lifted should not ask for the command again"
    );
}

#[test]
fn a_chord_is_the_modifiers_it_names_and_no_others() {
    let (mut world, _) = navigation_world(COMMAND_PAGE);

    hold_keys(&mut world, &["ControlLeft", "ShiftLeft"]);
    hold_keys(&mut world, &["ControlLeft", "ShiftLeft", "KeyS"]);
    assert_eq!(
        command_action(&world),
        None,
        "a chord naming control should not be what control and shift press"
    );

    hold_keys(&mut world, &["KeyS"]);
    assert_eq!(
        command_action(&world),
        None,
        "a chord naming control should not be what the key alone presses"
    );
}

#[test]
fn a_bare_key_is_a_chord_of_its_own() {
    let (mut world, canvas) = navigation_world(COMMAND_PAGE);
    let quit = node_index(&world, canvas, "#quit");

    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, quit, acacia_ui_api::UiActionId::from_name("quit"))],
        "a chord that names no modifier should be what the key alone presses"
    );
}

#[test]
fn a_chord_this_build_cannot_press_is_no_chord_at_all() {
    let (mut world, _) = navigation_world(COMMAND_PAGE);

    hold_keys(&mut world, &["Meta", "KeyS"]);
    assert_eq!(
        command_action(&world),
        None,
        "a chord naming a modifier this build has no key for should match \
         nothing rather than something near it"
    );
}

#[test]
fn the_element_focus_is_on_answers_the_keys_before_a_chord_does() {
    let (mut world, canvas) = navigation_world(TYPED_KEYS);
    let letter = node_index(&world, canvas, "#letter");

    hold_keys(&mut world, &["KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(
            canvas,
            letter,
            acacia_ui_api::UiActionId::from_name("letter")
        )],
        "with nothing typing, the bare key should stand for its command"
    );

    hold_keys(&mut world, &[]);
    click_at(&mut world, AT_ENTRY);
    key_and_text(&mut world, "KeyS", "s");
    assert_eq!(
        command_action(&world),
        None,
        "a key the field took as text should not also be a command"
    );
}

#[test]
fn a_key_a_slider_stepped_with_is_the_sliders_and_not_a_command() {
    let (mut world, canvas) = navigation_world(STEPPED_KEYS);
    let stepper = node_index(&world, canvas, "#stepper");

    hold_keys(&mut world, &["ArrowRight"]);
    assert_eq!(
        commands(&world),
        vec![(
            canvas,
            stepper,
            acacia_ui_api::UiActionId::from_name("stepper")
        )],
        "with nothing stepping, the arrow should stand for its command"
    );

    hold_keys(&mut world, &[]);
    click_at(&mut world, AT_DIAL);
    hold_keys(&mut world, &["ArrowRight"]);
    assert_eq!(
        command_action(&world),
        None,
        "an arrow the focused slider stepped with should not also be a command"
    );
}

#[test]
fn a_chord_written_nearer_focus_is_the_one_the_keys_mean() {
    let (mut world, canvas) = navigation_world(NESTED_COMMANDS);
    let outer = node_index(&world, canvas, "#outer");
    let inner = node_index(&world, canvas, "#inner");

    click_at(&mut world, AT_ELSEWHERE);
    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, outer, acacia_ui_api::UiActionId::from_name("outer"))],
        "with focus outside both, the first written should answer"
    );

    hold_keys(&mut world, &[]);
    click_at(&mut world, AT_INNER);
    assert_eq!(
        focused(&world, canvas),
        Some(inner),
        "the press should have put focus on the inner element"
    );
    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, inner, acacia_ui_api::UiActionId::from_name("inner"))],
        "the chord written where focus is should beat the one around it"
    );
}

#[test]
fn a_modal_scope_owns_the_keys_while_it_is_up() {
    let (mut world, canvas) = navigation_world(MODAL_COMMANDS);
    let ok = node_index(&world, canvas, "#ok");

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, ok, acacia_ui_api::UiActionId::from_name("ok"))],
        "the chord inside the dialog should be the one the keys mean"
    );

    hold_keys(&mut world, &["ControlLeft"]);
    hold_keys(&mut world, &["ControlLeft", "KeyP"]);
    assert_eq!(
        command_action(&world),
        None,
        "a chord only the page behind the dialog names should be unreachable"
    );
}

#[test]
fn a_chord_inside_a_control_that_is_turned_off_is_not_there() {
    let (mut world, canvas) = navigation_world(OFF_COMMANDS);
    let on = node_index(&world, canvas, "#on");

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        command_action(&world),
        None,
        "a chord on a control that is off should stand for nothing"
    );

    hold_keys(&mut world, &["ControlLeft"]);
    hold_keys(&mut world, &["ControlLeft", "KeyD"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, on, acacia_ui_api::UiActionId::from_name("on"))],
        "a chord beside it on a control that is on should still stand"
    );
}

#[test]
fn a_chord_does_what_invoking_the_element_does() {
    let (mut world, canvas) = navigation_world(OFF_COMMANDS);
    let flip = node_index(&world, canvas, "#flip");

    hold_keys(&mut world, &["ControlLeft", "KeyT"]);
    assert_eq!(
        addressed_change(&world, UiPropertyId::VALUE),
        vec![(canvas, flip)],
        "a chord on a toggle should flip it the way a press does"
    );
    assert!(
        world
            .resource::<UiDocumentStore>()
            .get(canvas)
            .expect("the canvas should still be mounted")
            .is_checked(flip),
        "the toggle should now be on"
    );
}

#[test]
fn only_the_window_holding_the_keys_answers_a_chord() {
    let (mut world, primary, second) = two_window_input_world(COMMAND_PAGE, COMMAND_PAGE);
    let save = node_index(&world, second, "#save");

    focus_window(&mut world, SECOND_WINDOW);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    window_keys(&mut world, SECOND_WINDOW, &["ControlLeft", "KeyS"]);
    route_frame(&mut world);
    assert_eq!(
        commands(&world),
        vec![(second, save, acacia_ui_api::UiActionId::from_name("save"))],
        "the chord should be answered by the window the keys are going to, \
         and by nothing on the window that lost them"
    );
    assert_eq!(
        focused(&world, primary),
        None,
        "the window that lost the keys should have taken nothing from them"
    );
}

#[test]
fn one_press_means_one_command_however_many_canvases_the_window_holds() {
    let (mut world, behind) = navigation_world(COMMAND_PAGE);
    let front = mount_routed_canvas(&mut world, COMMAND_PAGE, PRIMARY_WINDOW_ID, 1);
    settle_documents(&mut world);
    let save = node_index(&world, front, "#save");

    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(front, save, acacia_ui_api::UiActionId::from_name("save"))],
        "the canvas nearest the front should answer for the window, and the \
         one behind it should publish nothing"
    );
    assert_eq!(
        focused(&world, behind),
        None,
        "the canvas behind should have taken nothing from the keys"
    );
}

#[test]
fn meta_shortcuts_preserve_the_modifier_and_field_selection_owns_its_accelerator() {
    let select_chord = if cfg!(target_os = "macos") {
        "Meta+KeyA"
    } else {
        "Ctrl+KeyA"
    };
    let doc = format!(
        r#"<html><head><style>html, body {{ margin: 0; }} input, button {{ width: 100px; height: 40px; }}</style></head><body><input id="f" value="text"><button id="select" data-shortcut="{select_chord}" data-action="unexpected"></button><button id="save" data-shortcut="Meta+KeyS" data-action="save"></button></body></html>"#
    );
    let (mut world, entity) = navigation_world(&doc);
    let field = node_index(&world, entity, "#f");
    click_at(&mut world, ON_FIELD);
    hold_keys(&mut world, &[EDIT_ACCELERATOR, "KeyA"]);
    assert_eq!(canvas(&world, entity).selection().range(), 0..4);
    assert!(commands(&world).is_empty());
    hold_keys(&mut world, &["MetaLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        [(
            entity,
            node_index(&world, entity, "#save"),
            acacia_ui_api::UiActionId::from_name("save")
        )]
    );
    assert_eq!(focused(&world, entity), Some(field));
    assert!(world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Command, UiEventPhase::End))
        .all(|record| record
            .event
            .modifiers
            .contains(acacia_ui_api::UiActionModifiers::META)));
}

#[test]
fn a_released_chord_publishes_the_modifiers_held_at_its_key_press() {
    let (mut world, _) = navigation_world(COMMAND_PAGE);
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    for (key, pressed) in [
        ("ControlLeft", true),
        ("KeyS", true),
        ("KeyS", false),
        ("ControlLeft", false),
    ] {
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{key}"),
                pressed,
            },
        });
    }
    route_frame(&mut world);
    assert_eq!(
        command_action(&world),
        Some(acacia_ui_api::UiActionId::from_name("save"))
    );
    assert!(world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Command, UiEventPhase::End))
        .all(|record| record
            .event
            .modifiers
            .contains(acacia_ui_api::UiActionModifiers::CONTROL)));
}
