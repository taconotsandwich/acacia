//! Cancelable listeners and the defaults they control in one input pass.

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

struct Cancel {
    preactivated: bool,
    target: acacia_ui_api::UiListenerId,
}

impl acacia_ui_api::UiListenerHost for Cancel {
    fn dispatch(
        &self,
        world: &mut World,
        calls: &[acacia_ui_api::UiListenerCall<'_>],
        outcome: &mut acacia_ui_api::UiDispatchOutcome,
    ) {
        assert_eq!(calls.len(), 1);
        if self.preactivated {
            let handle = calls[0].action.origin;
            let store = world.resource::<UiDocumentStore>();
            let canvas = acacia_ui_mount::presentation::element_owner(&store, handle).unwrap();
            let state = store.get(canvas).unwrap();
            assert!(state.is_checked(state.resolve(handle).unwrap()));
        }
        outcome.default_prevented = calls[0].listener == self.target;
    }

    fn remove(&self, _: &mut World, _: acacia_ui_api::UiListenerId) {}
}

fn cancel_next(
    world: &mut World,
    canvas: acacia_core::Entity,
    node: u32,
    what: (UiEventId, UiEventPhase),
    preactivated: bool,
) {
    use acacia_ui_api::{
        UiCommandId, UiCommandListener, UiListenerHostKind, UiListenerHosts, UiListenerId, UiListenerOptions,
    };
    let state = world.resource_mut::<UiDocumentStore>().get_mut(canvas).unwrap();
    let target = state
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(1),
            element: state.identify(node),
            listener: UiListenerId::default(),
            event: what.0,
            phase: what.1,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: true.into(),
            },
        })
        .unwrap();
    let mut hosts = UiListenerHosts::default();
    hosts.set(UiListenerHostKind::Rust, Cancel { preactivated, target });
    world.insert_resource(hosts);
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
    cancel_next(&mut world, canvas, checkbox, CLICK, true);
    let from = cursor(&world);
    click_at(&mut world, ON_BOX);
    assert!(!checked(&world, canvas, checkbox));
    assert_eq!(reported(&world, from), [(checkbox, UiEventId::Click)]);

    let from = cursor(&world);
    click_at(&mut world, ON_BOX);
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
    cancel_next(&mut world, canvas, second, CLICK, true);
    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
    hold_keys(&mut world, &[]);
    assert!(checked(&world, canvas, first) && !checked(&world, canvas, second));
    assert_eq!(reported(&world, from), [(second, UiEventId::Click)]);

    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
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
    cancel_next(&mut world, canvas, settings, RESET, false);
    let from = cursor(&world);
    tap_key(&mut world, &[], "Space");
    assert_eq!(records(&world, from, RESET)[0].0, settings);
    assert!(!checked(&world, canvas, kept));

    tap_key(&mut world, &[], "Space");
    assert!(checked(&world, canvas, kept));
}

#[test]
fn a_canceled_command_does_not_run() {
    let (mut world, canvas) = navigation_world(PAGE);
    let pop = node_index(&world, canvas, "#pop");
    super::forms::focus(&mut world, canvas, "#show");
    cancel_next(&mut world, canvas, pop, COMMAND, false);
    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    assert_eq!(records(&world, from, COMMAND)[0].0, pop);
    hold_keys(&mut world, &[]);
    assert!(!is_open(&mut world, canvas, pop));

    hold_keys(&mut world, &["Enter"]);
    hold_keys(&mut world, &[]);
    assert!(is_open(&mut world, canvas, pop));
}

#[test]
fn a_canceled_submit_keeps_its_popup_open() {
    let (mut world, canvas) = navigation_world(PAGE);
    let dialog = open(&mut world, canvas, "#dialog");
    super::forms::focus(&mut world, canvas, "#done");
    cancel_next(&mut world, canvas, dialog, SUBMIT, false);
    use acacia_ui_api::{UiCommandId, UiCommandListener, UiListenerHostKind, UiListenerId, UiListenerOptions};
    let done = node_index(&world, canvas, "#done");
    let state = world.resource_mut::<UiDocumentStore>().get_mut(canvas).unwrap();
    state
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(2),
            element: state.identify(done),
            listener: UiListenerId::default(),
            event: CLICK.0,
            phase: CLICK.1,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: true.into(),
            },
        })
        .unwrap();
    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    let click = records(&world, from, CLICK)[0];
    let submit = records(&world, from, SUBMIT)[0];
    assert_eq!(click.0, done);
    assert_eq!(submit.0, dialog);
    assert!(click.1 < submit.1);
    hold_keys(&mut world, &[]);
    assert!(is_open(&mut world, canvas, dialog));

    hold_keys(&mut world, &["Enter"]);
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
    cancel_next(&mut world, canvas, keyed, KEYDOWN, false);
    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
    assert_eq!(records(&world, from, KEYDOWN)[0].0, keyed);
    hold_keys(&mut world, &[]);
    assert!(!checked(&world, canvas, keyed));
    assert!(reported(&world, from).is_empty());

    let from = cursor(&world);
    hold_keys(&mut world, &["Space"]);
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

/// Canceling Enter blocks both the field and form submit.
#[test]
fn a_canceled_keydown_in_a_field_does_not_submit_its_form() {
    let (mut world, canvas) = navigation_world(PAGE);
    let name = super::forms::focus(&mut world, canvas, "#name");
    let [go, signin] = ["#go", "#signin"].map(|selector| node_index(&world, canvas, selector));
    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
    assert_eq!(records(&world, from, KEYDOWN)[0].0, name);
    hold_keys(&mut world, &[]);
    assert!(records(&world, from, CLICK).is_empty());
    assert!(records(&world, from, SUBMIT).is_empty());

    let from = cursor(&world);
    hold_keys(&mut world, &["Enter"]);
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
    use acacia_window::WindowTextEvent::KeyText;
    let (mut world, canvas) = navigation_world(PAGE);
    let name = super::forms::focus(&mut world, canvas, "#name");

    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    let from = cursor(&world);
    key_with_text(&mut world, "KeyA", [KeyText("a".to_owned())]);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "");
    assert!(reported(&world, from).is_empty());

    let from = cursor(&world);
    key_with_text(&mut world, "KeyB", [KeyText("b".to_owned())]);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "b");
    assert_eq!(reported(&world, from), [(name, UiEventId::Input)]);

    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    hold_keys(&mut world, &["Backspace"]);
    hold_keys(&mut world, &[]);
    assert_eq!(
        field_text(&world, canvas, name),
        "b",
        "a canceled Backspace deletes nothing"
    );

    hold_keys(&mut world, &["Backspace"]);
    hold_keys(&mut world, &[]);
    assert_eq!(field_text(&world, canvas, name), "");
}

/// What an IME composition commits is no key's to cancel: it lands at once,
/// though a listened key goes down with it, and nothing waits for that key.
#[test]
fn a_composition_commits_though_its_keydown_is_heard() {
    use acacia_window::WindowTextEvent::{Committed, CompositionEnded, CompositionUpdated, KeyText};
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

    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    key_with_text(&mut world, "KeyN", [KeyText("n".to_owned())]);
    assert_eq!(field_text(&world, canvas, name), "");
    assert_eq!(
        self::canvas(&world, canvas).text_field(name).unwrap().preedit(),
        "にほん"
    );
    hold_keys(&mut world, &[]);

    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    key_with_text(
        &mut world,
        "KeyN",
        [Committed("日本".to_owned()), CompositionEnded, KeyText("n".to_owned())],
    );
    assert_eq!(field_text(&world, canvas, name), "日本");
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

    cancel_next(&mut world, canvas, checkbox, CLICK, true);
    let from = cursor(&world);
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    assert!(!checked(&world, canvas, checkbox));
    assert_eq!(reported(&world, from), [(checkbox, UiEventId::Click)]);

    let from = cursor(&world);
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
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
fn tab_then_printable_key_dispatches_at_the_new_focus_in_one_frame() {
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent};
    let (mut world, canvas) = navigation_world(r#"<html><body><input id="first"><input id="second"></body></html>"#);
    let first = super::forms::focus(&mut world, canvas, "#first");
    let second = node_index(&world, canvas, "#second");
    let from = cursor(&world);
    let frames = world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, AWAY_FROM_EVERYTHING, &[]);
    for kind in [
        WindowEventKind::KeyboardInput {
            control_path: "Keyboard/Tab".to_owned(),
            pressed: true,
        },
        WindowEventKind::Text(WindowTextEvent::KeyText("a".to_owned())),
        WindowEventKind::KeyboardInput {
            control_path: "Keyboard/KeyA".to_owned(),
            pressed: true,
        },
    ] {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind,
        });
    }
    route_frame(&mut world);
    assert_eq!(
        records(&world, from, KEYDOWN)
            .iter()
            .map(|record| record.0)
            .collect::<Vec<_>>(),
        [first, second]
    );
    assert_eq!(field_text(&world, canvas, first), "");
    assert_eq!(field_text(&world, canvas, second), "a");
}

#[test]
fn a_canceled_key_keeps_an_independent_commit_without_preedit() {
    use acacia_window::WindowTextEvent::{Committed, KeyText};
    for key in ["KeyA", "Unidentified"] {
        let (mut world, canvas) = navigation_world(PAGE);
        let name = super::forms::focus(&mut world, canvas, "#name");
        cancel_next(&mut world, canvas, name, KEYDOWN, false);
        key_with_text(&mut world, key, [Committed("あ".to_owned()), KeyText("a".to_owned())]);
        assert_eq!(field_text(&world, canvas, name), "あ", "{key}");
    }
}

#[test]
fn canceled_tab_escape_and_shortcut_skip_their_defaults() {
    let html = PAGE
        .replace(r#"id="show""#, r#"id="show" aria-keyshortcuts="F2""#)
        .replace(r#"id="dialog" popover="manual""#, r#"id="dialog" popover="auto""#);
    let (mut world, canvas) = navigation_world(&html);
    let name = super::forms::focus(&mut world, canvas, "#name");
    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    tap_key(&mut world, &[], "Tab");
    assert_eq!(self::canvas(&world, canvas).focused_node, Some(name));

    cancel_next(&mut world, canvas, name, KEYDOWN, false);
    tap_key(&mut world, &[], "F2");
    let pop = node_index(&world, canvas, "#pop");
    assert!(!is_open(&mut world, canvas, pop));
    tap_key(&mut world, &[], "F2");
    assert!(is_open(&mut world, canvas, pop));

    let dialog = open(&mut world, canvas, "#dialog");
    let done = super::forms::focus(&mut world, canvas, "#done");
    let from = cursor(&world);
    cancel_next(&mut world, canvas, done, KEYDOWN, false);
    tap_key(&mut world, &[], "Escape");
    assert_eq!(records(&world, from, KEYDOWN)[0].0, done);
    assert!(is_open(&mut world, canvas, dialog));
    tap_key(&mut world, &[], "Escape");
    assert!(!is_open(&mut world, canvas, dialog));
}

#[test]
fn canceled_space_release_consumes_the_armed_activation() {
    let (mut world, canvas) = navigation_world(PAGE);
    let show = super::forms::focus(&mut world, canvas, "#show");
    let pop = node_index(&world, canvas, "#pop");
    cancel_next(&mut world, canvas, show, (UiEventId::Key, UiEventPhase::End), false);
    tap_key(&mut world, &[], "Space");
    assert!(!is_open(&mut world, canvas, pop));
    tap_key(&mut world, &[], "Space");
    assert!(is_open(&mut world, canvas, pop));
}
