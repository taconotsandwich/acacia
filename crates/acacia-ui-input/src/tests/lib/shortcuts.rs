


/// The same chord written twice, once around the other, with somewhere else to
/// put focus so neither is near it.
const NESTED_COMMANDS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#outer { width: 200px; height: 40px; }
#inner { width: 200px; height: 40px; }
#elsewhere { width: 200px; height: 40px; }
</style></head><body><div id="outer" command="--outer" aria-keyshortcuts="Control+S"><div id="inner" tabindex="0" command="--inner" aria-keyshortcuts="Control+S"></div></div><div id="elsewhere" tabindex="0"></div></body></html>"#;

/// A dialog that is up from the start over a page that still has chords of its
/// own: one the dialog also names, and one only the page names.
const MODAL_COMMANDS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#alone { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; }
#ok { width: 200px; height: 40px; }
</style></head><body><div id="page" command="--page" aria-keyshortcuts="Control+S"></div><div id="alone" command="--alone" aria-keyshortcuts="Control+P"></div><div id="dialog" acacia-focus-scope="modal"><div id="ok" tabindex="0" command="--ok" aria-keyshortcuts="Control+S"></div></div></body></html>"#;

/// A field beside a bare-letter chord, so the same key is both something typed
/// and something asked for.
const TYPED_KEYS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#entry { width: 70px; height: 40px; }
#letter { width: 70px; height: 40px; }
</style></head><body><input id="entry" type="text" value="ab"></input><div id="letter" command="--letter" aria-keyshortcuts="S"></div></body></html>"#;

/// A slider beside an arrow-key chord, so the same key is both a step and
/// something asked for.
const STEPPED_KEYS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#dial { width: 70px; height: 40px; }
#stepper { width: 70px; height: 40px; }
</style></head><body><input id="dial" type="range" min="0" max="10" value="5"><div id="stepper" command="--stepper" aria-keyshortcuts="ArrowRight"></div></body></html>"#;

/// A button turned off next to one that is not, and a toggle a chord flips.
const OFF_COMMANDS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#off { width: 60px; height: 40px; }
#on { width: 60px; height: 40px; }
#flip { width: 60px; height: 40px; }
</style></head><body><button id="off" disabled command="--off" aria-keyshortcuts="Control+S"></button><button id="on" command="--on" aria-keyshortcuts="Control+D"></button><input id="flip" type="checkbox" aria-keyshortcuts="Control+T"></body></html>"#;

/// Where the elements of the pages above sit.
const AT_INNER: [f32; 2] = [100.0, 20.0];
const AT_ELSEWHERE: [f32; 2] = [100.0, 60.0];
const AT_ENTRY: [f32; 2] = [35.0, 20.0];
const AT_DIAL: [f32; 2] = [35.0, 20.0];

/// The command this frame published, when it published exactly one.
fn command_action(world: &World) -> Option<acacia_ui_api::UIActionId> {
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
pub(crate) fn a_chord_stands_for_the_command_the_element_named() {
    crate::test_support::a_chord_stands_for_the_command_the_element_named();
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
        vec![(canvas, quit, acacia_ui_api::UIActionId::from_name("--quit"))],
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
            acacia_ui_api::UIActionId::from_name("--letter")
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
            acacia_ui_api::UIActionId::from_name("--stepper")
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
        vec![(canvas, outer, acacia_ui_api::UIActionId::from_name("--outer"))],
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
        vec![(canvas, inner, acacia_ui_api::UIActionId::from_name("--inner"))],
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
        vec![(canvas, ok, acacia_ui_api::UIActionId::from_name("--ok"))],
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
        vec![(canvas, on, acacia_ui_api::UIActionId::from_name("--on"))],
        "a chord beside it on a control that is on should still stand"
    );
}

#[test]
fn a_chord_does_what_invoking_the_element_does() {
    let (mut world, canvas) = navigation_world(OFF_COMMANDS);
    let flip = node_index(&world, canvas, "#flip");

    hold_keys(&mut world, &["ControlLeft", "KeyT"]);
    assert_eq!(
        addressed_change(&world, UIPropertyId::VALUE),
        vec![(canvas, flip)],
        "a chord on a toggle should flip it the way a press does"
    );
    assert!(
        world
            .resource::<UIDocumentStore>()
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
        vec![(second, save, acacia_ui_api::UIActionId::from_name("--save"))],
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
        vec![(front, save, acacia_ui_api::UIActionId::from_name("--save"))],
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
        "Meta+A"
    } else {
        "Control+A"
    };
    let doc = format!(
        r#"<!DOCTYPE html><html><head><style>html, body {{ margin: 0; }} input, button {{ width: 100px; height: 40px; }}</style></head><body><input id="f" value="text"><button id="select" aria-keyshortcuts="{select_chord}" command="--unexpected"></button><button id="save" aria-keyshortcuts="Meta+S" command="--save"></button></body></html>"#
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
            acacia_ui_api::UIActionId::from_name("--save")
        )]
    );
    assert_eq!(focused(&world, entity), Some(field));
    assert!(world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .all(|record| record
            .event
            .modifiers
            .contains(acacia_ui_api::UIActionModifiers::META)));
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
        Some(acacia_ui_api::UIActionId::from_name("--save"))
    );
    assert!(world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .all(|record| record
            .event
            .modifiers
            .contains(acacia_ui_api::UIActionModifiers::CONTROL)));
}

#[test]
fn aria_keyshortcuts_on_text_input_focuses_with_keyboard_modality_and_selects_all() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#other { position: absolute; left: 0; top: 0; width: 100px; height: 24px; }
#search { position: absolute; left: 0; top: 30px; width: 120px; height: 24px; }
</style></head><body><button id="other">Go</button>
<input id="search" value="hello" aria-keyshortcuts="Control+F"></body></html>"#;
    let (mut world, entity) = navigation_world(doc);
    let other = node_index(&world, entity, "#other");
    let search = node_index(&world, entity, "#search");

    click_at(&mut world, [20.0, 10.0]);
    assert_eq!(focused(&world, entity), Some(other));

    hold_keys(&mut world, &["ControlLeft", "KeyF"]);
    assert_eq!(focused(&world, entity), Some(search));
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::End)),
        vec![(entity, other)]
    );
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::Start)),
        vec![(entity, search)]
    );
    {
        let state = canvas(&world, entity);
        assert!(state.focus_visible, "shortcut focuses TextInput with keyboard modality");
        assert_eq!(state.selection().range(), 0..5, "shortcut selects all existing text");
    }
    hold_keys(&mut world, &[]);

    type_text(&mut world, PRIMARY_WINDOW_ID, "ok");
    assert_eq!(
        canvas(&world, entity).direct_text_content(search).as_deref(),
        Some("ok"),
        "typing replaces the selected text"
    );
}

#[test]
fn space_separated_aria_chords_digits_and_punctuation_fire_with_matched_modifiers() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; display: flex; }
button { width: 40px; height: 24px; }
</style></head><body>
<button id="save" command="--save" aria-keyshortcuts="Control+S Meta+S"></button>
<button id="slash" command="--slash" aria-keyshortcuts="/"></button>
<button id="num" command="--num" aria-keyshortcuts="Shift+1 Alt+2"></button>
<button id="dash" command="--dash" aria-keyshortcuts="-"></button>
</body></html>"#;
    let (mut world, canvas) = navigation_world(doc);
    let save = node_index(&world, canvas, "#save");
    let slash = node_index(&world, canvas, "#slash");
    let num = node_index(&world, canvas, "#num");
    let dash = node_index(&world, canvas, "#dash");

    hold_keys(&mut world, &["MetaLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, save, acacia_ui_api::UIActionId::from_name("--save"))]
    );
    assert!(world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .all(|record| record.event.modifiers == acacia_ui_api::UIActionModifiers::META));
    hold_keys(&mut world, &[]);

    for (pressed, expected_node, action) in [
        (&["Slash"][..], slash, "slash"),
        (&["ShiftLeft", "Digit1"][..], num, "num"),
        (&["AltLeft", "Digit2"][..], num, "num"),
        (&["Minus"][..], dash, "dash"),
    ] {
        hold_keys(&mut world, pressed);
        assert_eq!(
            commands(&world),
            vec![(canvas, expected_node, acacia_ui_api::UIActionId::from_name(&format!("--{action}")))]
        );
        hold_keys(&mut world, &[]);
    }
}

#[test]
fn legacy_shortcut_attribute_and_non_aria_syntax_do_not_fire() {
    let legacy = concat!("data", "-shortcut=\"Control+S\"");
    let doc = format!(
        r#"<!DOCTYPE html><html><body>
<button id="legacy" command="--legacy" {legacy}></button>
<button id="oldmod" command="--oldmod" aria-keyshortcuts="ctrl+KeyD"></button>
<button id="trailing" command="--trailing" aria-keyshortcuts="Control+"></button>
<button id="twokeys" command="--twokeys" aria-keyshortcuts="Control+S+D"></button>
<button id="unknown" command="--unknown" aria-keyshortcuts="?"></button>
</body></html>"#
    );
    let (mut world, _) = navigation_world(&doc);

    for keys in [
        &["ControlLeft", "KeyS"][..],
        &["ControlLeft", "KeyD"][..],
        &["Slash"][..],
    ] {
        hold_keys(&mut world, keys);
        assert!(commands(&world).is_empty(), "{keys:?} should not match");
        hold_keys(&mut world, &[]);
    }
    assert!(crate::shortcut::parse("Control+").is_none());
    assert!(crate::shortcut::parse("+").is_none());
}

#[test]
fn equal_rank_shortcuts_keep_earlier_element_in_document_order() {
    let doc = r#"<!DOCTYPE html><html><body>
<button id="first" command="--first" aria-keyshortcuts="Control+S"></button>
<button id="second" command="--second" aria-keyshortcuts="Control+S"></button>
</body></html>"#;
    let (mut world, canvas) = navigation_world(doc);
    let first = node_index(&world, canvas, "#first");
    hold_keys(&mut world, &["ControlLeft", "KeyS"]);
    assert_eq!(
        commands(&world),
        vec![(canvas, first, acacia_ui_api::UIActionId::from_name("--first"))]
    );
}
