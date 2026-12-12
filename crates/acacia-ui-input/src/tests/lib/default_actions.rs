//! What a cancelable event goes on to do waits for the listeners an element
//! names for it, and a listener that cancels it stops it (DOM §2.10): a
//! click's activation, with the checkedness its checkbox or radio took as
//! it was dispatched put back (HTML §4.10.5.5), a reset, a built-in command,
//! a popup's submission, what a key activates, submits, types or edits, and
//! what assistive technology's click activates.

use super::*;

const CLICK: (UiEventId, UiEventPhase) = (UiEventId::Click, UiEventPhase::End);
const KEYDOWN: (UiEventId, UiEventPhase) = (UiEventId::Key, UiEventPhase::Start);
const SUBMIT: (UiEventId, UiEventPhase) = (UiEventId::Submit, UiEventPhase::End);
const RESET: (UiEventId, UiEventPhase) = (UiEventId::Reset, UiEventPhase::End);
const COMMAND: (UiEventId, UiEventPhase) = (UiEventId::Command, UiEventPhase::End);
const REPORTED: [UiEventId; 3] = [UiEventId::Click, UiEventId::Input, UiEventId::Change];

const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; width: 300px; height: 400px; }
input, button { display: block; width: 60px; height: 20px; }
[popover] { width: 100px; height: 60px; }
</style></head><body>
<input id="box" type="checkbox" acacia-on="click">
<input id="first" type="radio" name="pick" checked><input id="second" type="radio" name="pick" acacia-on="click">
<input id="keyed" type="checkbox" acacia-on="keydown">
<form id="settings" acacia-on="reset"><input id="kept" type="checkbox" checked>
<button id="clear" type="reset">Clear</button></form>
<form id="signin"><input id="name" acacia-on="keydown"><button id="go">Go</button></form>
<button id="show" command="show-popover" commandfor="pop">Show</button>
<div id="pop" popover="manual" acacia-on="command"></div>
<div id="dialog" popover="manual" acacia-on="submit"><button id="done" type="submit">Done</button></div>
</body></html>"#;

/// The middle of `#box`, the first box on the page.
const ON_BOX: [f32; 2] = [10.0, 10.0];

/// The sequence the next action published takes.
fn cursor(world: &World) -> u64 {
    world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor()
}

/// Where each record of `what` published since `from` was delivered, and
/// its sequence.
fn records(world: &World, from: u64, what: (UiEventId, UiEventPhase)) -> Vec<(u32, u64)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= from && record.event.what() == what)
        .map(|record| (record.node, record.event.sequence))
        .collect()
}

/// Where each click, input and change published since `from` went.
fn reported(world: &World, from: u64) -> Vec<(u32, UiEventId)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= from && REPORTED.contains(&record.event.event))
        .map(|record| (record.node, record.event.event))
        .collect()
}

/// The only record of `what` published since `from`, which a listener
/// cancels.
fn heard(world: &World, from: u64, what: (UiEventId, UiEventPhase), at: u32) -> u64 {
    match records(world, from, what).as_slice() {
        &[(node, sequence)] if node == at => sequence,
        other => panic!("one {what:?} at {at}, got {other:?}"),
    }
}

/// Cancel the published record `sequence` names, as its listener would.
fn prevent(world: &mut World, canvas: acacia_core::Entity, sequence: u64) -> bool {
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .unwrap()
        .prevent_default(sequence)
}

fn checked(world: &World, canvas: acacia_core::Entity, node: u32) -> bool {
    self::canvas(world, canvas).is_checked(node)
}

/// Open the popup `selector` names, with nothing else changed.
fn open(world: &mut World, canvas: acacia_core::Entity, selector: &str) -> u32 {
    let popup = node_index(world, canvas, selector);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(canvas).unwrap();
        let element = state.identify(popup);
        assert!(acacia_ui_mount::try_presentation_open_popup(state, None, canvas, element, None).unwrap());
    }
    settle_documents(world);
    popup
}

fn is_open(world: &mut World, canvas: acacia_core::Entity, popup: u32) -> bool {
    settle_documents(world);
    self::canvas(world, canvas).popups.is_open(popup)
}

#[test]
fn a_canceled_click_puts_a_checkbox_back_and_reports_no_change() {
    let (mut world, canvas) = navigation_world(PAGE);
    let checkbox = node_index(&world, canvas, "#box");
    let from = cursor(&world);
    click_at(&mut world, ON_BOX);
    assert!(
        checked(&world, canvas, checkbox),
        "the checkbox changes as the click is dispatched"
    );
    let click = heard(&world, from, CLICK, checkbox);
    assert!(prevent(&mut world, canvas, click));
    assert!(!prevent(&mut world, canvas, click), "a click is canceled once");
    ui_default_action_system(&mut world);
    assert!(!checked(&world, canvas, checkbox));
    assert_eq!(reported(&world, from), [(checkbox, UiEventId::Click)]);

    let from = cursor(&world);
    click_at(&mut world, ON_BOX);
    assert_eq!(reported(&world, from), [(checkbox, UiEventId::Click)]);
    ui_default_action_system(&mut world);
    assert!(checked(&world, canvas, checkbox));
    assert_eq!(
        reported(&world, from),
        [
            (checkbox, UiEventId::Click),
            (checkbox, UiEventId::Input),
            (checkbox, UiEventId::Change)
        ]
    );
}

#[test]
fn a_canceled_click_gives_a_radio_group_back_the_member_it_had() {
    let (mut world, canvas) = navigation_world(PAGE);
    let [first, second] = ["#first", "#second"].map(|selector| node_index(&world, canvas, selector));
    super::forms::focus(&mut world, canvas, "#second");
    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
    assert!(checked(&world, canvas, second) && !checked(&world, canvas, first));
    let click = heard(&world, from, CLICK, second);
    assert!(prevent(&mut world, canvas, click));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(checked(&world, canvas, first) && !checked(&world, canvas, second));
    assert_eq!(reported(&world, from), [(second, UiEventId::Click)]);

    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(checked(&world, canvas, second) && !checked(&world, canvas, first));
    assert_eq!(
        reported(&world, from),
        [
            (second, UiEventId::Click),
            (second, UiEventId::Input),
            (second, UiEventId::Change)
        ]
    );
}

#[test]
fn a_canceled_reset_leaves_its_form_as_it_is() {
    let (mut world, canvas) = navigation_world(PAGE);
    let kept = super::forms::focus(&mut world, canvas, "#kept");
    tap_key(&mut world, &[], "Space");
    assert!(!checked(&world, canvas, kept));
    let settings = node_index(&world, canvas, "#settings");
    super::forms::focus(&mut world, canvas, "#clear");
    let from = cursor(&world);
    tap_key(&mut world, &[], "Space");
    let reset = heard(&world, from, RESET, settings);
    assert!(!checked(&world, canvas, kept), "the form waits for its listener");
    assert!(prevent(&mut world, canvas, reset));
    ui_default_action_system(&mut world);
    assert!(!checked(&world, canvas, kept));

    tap_key(&mut world, &[], "Space");
    ui_default_action_system(&mut world);
    assert!(checked(&world, canvas, kept));
}

#[test]
fn a_canceled_command_does_not_run() {
    let (mut world, canvas) = navigation_world(PAGE);
    let pop = node_index(&world, canvas, "#pop");
    super::forms::focus(&mut world, canvas, "#show");
    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    let command = heard(&world, from, COMMAND, pop);
    assert!(!is_open(&mut world, canvas, pop), "the popover waits for its listener");
    assert!(prevent(&mut world, canvas, command));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(!is_open(&mut world, canvas, pop));

    hold_keys(&mut world, &["Enter"]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(is_open(&mut world, canvas, pop));
}

#[test]
fn a_canceled_submit_keeps_its_popup_open() {
    let (mut world, canvas) = navigation_world(PAGE);
    let dialog = open(&mut world, canvas, "#dialog");
    super::forms::focus(&mut world, canvas, "#done");
    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    let submit = heard(&world, from, SUBMIT, dialog);
    assert!(prevent(&mut world, canvas, submit));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(is_open(&mut world, canvas, dialog));

    hold_keys(&mut world, &["Enter"]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(!is_open(&mut world, canvas, dialog));
}

/// A key a listener cancels activates nothing: the checkbox neither hears a
/// click nor changes. Uncanceled, the key's click is dispatched with its
/// default and the checkbox changes.
#[test]
fn a_canceled_keydown_activates_nothing() {
    let (mut world, canvas) = navigation_world(PAGE);
    let keyed = super::forms::focus(&mut world, canvas, "#keyed");
    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
    let key = heard(&world, from, KEYDOWN, keyed);
    assert!(
        reported(&world, from).is_empty(),
        "the activation waits for the key's listener"
    );
    assert!(prevent(&mut world, canvas, key));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(!checked(&world, canvas, keyed));
    assert!(reported(&world, from).is_empty());

    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(checked(&world, canvas, keyed));
    assert_eq!(
        reported(&world, from),
        [
            (keyed, UiEventId::Click),
            (keyed, UiEventId::Input),
            (keyed, UiEventId::Change)
        ]
    );
}

/// Enter in a field reports `submit` at the field at once; submitting its
/// form is the key's default, which a canceled keydown stops.
#[test]
fn a_canceled_keydown_in_a_field_does_not_submit_its_form() {
    let (mut world, canvas) = navigation_world(PAGE);
    let name = super::forms::focus(&mut world, canvas, "#name");
    let [go, signin] = ["#go", "#signin"].map(|selector| node_index(&world, canvas, selector));
    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    assert_eq!(records(&world, from, SUBMIT).len(), 1);
    heard(&world, from, SUBMIT, name);
    let key = heard(&world, from, KEYDOWN, name);
    assert!(prevent(&mut world, canvas, key));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert!(records(&world, from, CLICK).is_empty());
    assert_eq!(records(&world, from, SUBMIT).len(), 1);

    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    let nodes = |what| -> Vec<u32> { records(&world, from, what).into_iter().map(|(node, _)| node).collect() };
    assert_eq!(nodes(CLICK), [go]);
    assert_eq!(nodes(SUBMIT), [name, signin]);
}

/// Route one frame in which the window reports `text` and then `key` going
/// down: the text is what that key typed.
fn key_with_text(world: &mut World, key: &str, text: impl IntoIterator<Item = acacia_window::WindowTextEvent>) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, AWAY_FROM_EVERYTHING, &[]);
    for event in text {
        window_text(world, PRIMARY_WINDOW_ID, event);
    }
    window_keys(world, PRIMARY_WINDOW_ID, &[key]);
    route_frame(world);
}

/// The text a key types and the edit it makes are its keydown's default: a
/// field whose keydown a listener canceled types and deletes nothing and
/// reports no input. Let through, they land once the listener had its frame.
#[test]
fn a_canceled_keydown_types_and_deletes_nothing() {
    use acacia_window::WindowTextEvent::Committed;
    let (mut world, canvas) = navigation_world(PAGE);
    let name = super::forms::focus(&mut world, canvas, "#name");

    let from = cursor(&world);
    key_with_text(&mut world, "KeyA", [Committed("a".to_owned())]);
    assert_eq!(
        field_text(&world, canvas, name),
        "",
        "the text waits for the key's listener"
    );
    let key = heard(&world, from, KEYDOWN, name);
    assert!(prevent(&mut world, canvas, key));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "");
    assert!(reported(&world, from).is_empty());

    let from = cursor(&world);
    key_with_text(&mut world, "KeyB", [Committed("b".to_owned())]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "b");
    assert_eq!(reported(&world, from), [(name, UiEventId::Input)]);

    let from = cursor(&world);
    hold_keys(&mut world, &["Backspace"]);
    let key = heard(&world, from, KEYDOWN, name);
    assert!(prevent(&mut world, canvas, key));
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert_eq!(
        field_text(&world, canvas, name),
        "b",
        "a canceled Backspace deletes nothing"
    );

    hold_keys(&mut world, &["Backspace"]);
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "");
}

/// What an IME composition commits is no key's to cancel: it lands at once,
/// though a listened key goes down with it, and nothing waits for that key.
#[test]
fn a_composition_commits_though_its_keydown_is_heard() {
    use acacia_window::WindowTextEvent::{Committed, CompositionEnded, CompositionUpdated};
    let (mut world, canvas) = navigation_world(PAGE);
    let name = super::forms::focus(&mut world, canvas, "#name");
    let composing = CompositionUpdated {
        text: "にほん".to_owned(),
        selection: None,
    };
    key_with_text(&mut world, "KeyN", [composing]);
    hold_keys(&mut world, &[]);
    assert_eq!(
        field_text(&world, canvas, name),
        "",
        "a preedit is not the field's text"
    );

    let from = cursor(&world);
    key_with_text(&mut world, "KeyN", [Committed("日本".to_owned()), CompositionEnded]);
    assert_eq!(field_text(&world, canvas, name), "日本");
    let key = heard(&world, from, KEYDOWN, name);
    assert!(!prevent(&mut world, canvas, key), "the key holds nothing to cancel");
    ui_default_action_system(&mut world);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "日本");
}

/// An invoke from assistive technology is a click, as a browser makes one:
/// a listener that cancels it puts the checkbox back, and let through, the
/// box changes as any click changes it.
#[test]
fn a_canceled_click_from_assistive_technology_changes_nothing() {
    let (mut world, canvas) = accessible_canvas(PAGE, 300, 400, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let checkbox = node_index(&world, canvas, "#box");
    let id = platform_id(&world, canvas, "box");

    let from = cursor(&world);
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    assert!(
        checked(&world, canvas, checkbox),
        "the checkbox changes as the click is dispatched"
    );
    let click = heard(&world, from, CLICK, checkbox);
    assert!(prevent(&mut world, canvas, click));
    ui_default_action_system(&mut world);
    assert!(!checked(&world, canvas, checkbox));
    assert_eq!(reported(&world, from), [(checkbox, UiEventId::Click)]);

    let from = cursor(&world);
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    ui_default_action_system(&mut world);
    assert!(checked(&world, canvas, checkbox));
    assert_eq!(
        reported(&world, from),
        [
            (checkbox, UiEventId::Click),
            (checkbox, UiEventId::Input),
            (checkbox, UiEventId::Change)
        ]
    );
}
