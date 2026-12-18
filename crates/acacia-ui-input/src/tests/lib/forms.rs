//! A form's buttons and fields act on the form (HTML §4.10.6, §4.10.21): a
//! submit button reports `submit` at its form, a reset button puts the form
//! back as written, and Enter in a field submits implicitly.

use super::*;

const SUBMIT: (UIEventId, UIEventPhase) = (UIEventId::Submit, UIEventPhase::End);
const CLICK: (UIEventId, UIEventPhase) = (UIEventId::Click, UIEventPhase::End);
const RESET: (UIEventId, UIEventPhase) = (UIEventId::Reset, UIEventPhase::End);

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 300px; height: 300px; }
input, button { display: block; width: 60px; height: 20px; }
[popover] { width: 100px; height: 60px; }
</style></head><body>
<form id="signin">
  <input id="name"><input id="pass" type="password"><button id="go" command="--sign-in">Go</button>
</form>
<form id="search"><input id="query"></form>
<form id="pair"><input id="first"><input id="second"></form>
<form id="settings"><input id="on" type="checkbox" checked><button id="clear" type="reset">Clear</button></form>
<div id="pop" popover="manual">
  <form id="inner"><button id="ok" type="submit">OK</button></form>
  <button id="close" type="submit">Close</button>
</div>
</body></html>"#;

pub(super) fn focus(world: &mut World, canvas: acacia_core::Entity, selector: &str) -> u32 {
    let node = node_index(world, canvas, selector);
    let store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(canvas).unwrap();
    let element = state.identify(node);
    acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
    node
}

/// The `submit` actions this frame reported, and the command each carries.
fn submits(world: &World) -> Vec<(u32, acacia_ui_api::UIActionId)> {
    let queue = world.resource::<acacia_events::EngineEventQueue>();
    let actions = queue.current_frame_ui_actions();
    let mut fired = Vec::new();
    for record in actions.iter().filter(|record| record.event.what() == SUBMIT) {
        match record.event.payload.data() {
            Ok(UIActionPayloadData::Command(command)) => fired.push((record.node, command.action)),
            other => panic!("submit carries a command, got {other:?}"),
        }
    }
    fired
}

fn press_enter(world: &mut World) {
    hold_keys(world, &["Enter"]);
}

#[test]
fn a_submit_button_reports_submit_at_its_form_after_its_click() {
    let (mut world, canvas) = navigation_world(PAGE);
    let go = focus(&mut world, canvas, "#go");
    press_enter(&mut world);
    let form = node_index(&world, canvas, "#signin");
    assert_eq!(
        submits(&world),
        [(form, acacia_ui_api::UIActionId::from_name("--sign-in"))]
    );
    let kinds = frame_kinds(&world);
    let click = kinds.iter().position(|kind| *kind == CLICK).unwrap();
    let submit = kinds.iter().position(|kind| *kind == SUBMIT).unwrap();
    assert!(click < submit, "{kinds:?}");
    assert_eq!(addressed(&world, CLICK), [(canvas, go)]);
}

/// Enter in a field activates the form's default button, which hears a
/// click and submits; a form without one submits from its only field, and
/// one with two fields and no button does nothing.
#[test]
fn enter_in_a_field_submits_its_form_implicitly() {
    let (mut world, canvas) = navigation_world(PAGE);
    let field = focus(&mut world, canvas, "#pass");
    press_enter(&mut world);
    let go = node_index(&world, canvas, "#go");
    let signin = node_index(&world, canvas, "#signin");
    assert_eq!(addressed(&world, CLICK), [(canvas, go)]);
    let at_form: Vec<_> = submits(&world)
        .into_iter()
        .filter(|(node, _)| *node == signin)
        .collect();
    assert_eq!(at_form, [(signin, acacia_ui_api::UIActionId::from_name("--sign-in"))]);
    assert!(
        submits(&world).iter().any(|(node, _)| *node == field),
        "the field still reports its own submit"
    );
    hold_keys(&mut world, &[]);

    focus(&mut world, canvas, "#query");
    press_enter(&mut world);
    let search = node_index(&world, canvas, "#search");
    assert!(submits(&world).iter().any(|(node, _)| *node == search));
    hold_keys(&mut world, &[]);

    focus(&mut world, canvas, "#first");
    press_enter(&mut world);
    let pair = node_index(&world, canvas, "#pair");
    assert!(!submits(&world).iter().any(|(node, _)| *node == pair));
}

/// HTML §4.10.21.4: a reset button's click reports `reset` at its form,
/// which then goes back as written without reporting a change.
#[test]
fn a_reset_button_reports_reset_at_its_form_and_puts_it_back_as_written() {
    let (mut world, canvas) = navigation_world(PAGE);
    let on = focus(&mut world, canvas, "#on");
    tap_key(&mut world, &[], "Space");
    assert!(!self::canvas(&world, canvas).is_checked(on));
    let clear = focus(&mut world, canvas, "#clear");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();
    tap_key(&mut world, &[], "Space");
    assert!(self::canvas(&world, canvas).is_checked(on));
    let settings = node_index(&world, canvas, "#settings");
    let watched = [
        UIEventId::Click,
        UIEventId::Reset,
        UIEventId::Submit,
        UIEventId::Change,
        UIEventId::Input,
    ];
    let fired: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .filter(|record| watched.contains(&record.event.what().0))
        .map(|record| (record.node, record.event.what()))
        .collect();
    assert_eq!(fired, [(clear, CLICK), (settings, RESET)]);
}

/// A submit button in a form inside a popup submits the form and leaves the
/// popup open; one outside any form still submits and closes the popup.
#[test]
fn a_form_button_in_a_popup_answers_to_its_form() {
    let (mut world, canvas) = navigation_world(PAGE);
    let pop = node_index(&world, canvas, "#pop");
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(canvas).unwrap();
        let element = state.identify(pop);
        assert!(acacia_ui_mount::try_presentation_open_popup(state, None, canvas, element, None).unwrap());
    }
    settle_documents(&mut world);
    focus(&mut world, canvas, "#ok");
    press_enter(&mut world);
    let inner = node_index(&world, canvas, "#inner");
    assert_eq!(submits(&world), [(inner, acacia_ui_api::UIActionId::NONE)]);
    hold_keys(&mut world, &[]);
    settle_documents(&mut world);
    assert!(self::canvas(&world, canvas).popups.is_open(pop));

    focus(&mut world, canvas, "#close");
    press_enter(&mut world);
    assert_eq!(submits(&world), [(pop, acacia_ui_api::UIActionId::NONE)]);
    hold_keys(&mut world, &[]);
    settle_documents(&mut world);
    assert!(!self::canvas(&world, canvas).popups.is_open(pop));
}
