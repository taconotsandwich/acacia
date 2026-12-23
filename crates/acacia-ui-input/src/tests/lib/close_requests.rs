//! What asks a popup to close, and what a listener of `cancel` can refuse.

use acacia_ui_api::UIPopupReason;

use super::default_actions::{KEYDOWN, cancel_next, cursor, records};
use super::*;

const CANCEL: (UIEventId, UIEventPhase) = (UIEventId::Submit, UIEventPhase::Cancel);
const CLOSE: (UIEventId, UIEventPhase) = (UIEventId::Popup, UIEventPhase::End);

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
dialog, [popover] { position: absolute; left: 0; top: 40px; width: 80px; height: 40px; margin: 0; padding: 0; }
button { display: block; width: 60px; height: 15px; }
</style></head><body>
<dialog id="dialog" closedby="any">
<button id="cancel" type="cancel">Cancel</button>
<button id="request" command="request-close" commandfor="dialog">Close</button>
</dialog>
<button id="outside" command="request-close" commandfor="dialog">Close</button>
<dialog id="second" closedby="any"></dialog>
<div id="popover" popover="auto"></div>
</body></html>"#;

/// The four things a person does that ask `#dialog` to close, and the reason
/// each gives.
const ASKS: [(&str, UIPopupReason); 4] = [
    ("Escape", UIPopupReason::Escape),
    ("away", UIPopupReason::ClickAway),
    ("#cancel", UIPopupReason::Cancel),
    ("#request", UIPopupReason::Cancel),
];

/// Do what `ask` names for one frame, and let go in the next. Answers what
/// closed, and why.
fn ask(world: &mut World, canvas: acacia_core::Entity, ask: &str) -> Vec<(Entity, UIPopupReason)> {
    match ask {
        "Escape" => hold_keys(world, &["Escape"]),
        "away" => press_at(world, AWAY_FROM_EVERYTHING),
        button => {
            super::forms::focus(world, canvas, button);
            hold_keys(world, &["Enter"]);
        }
    }
    let closed = closed(world);
    hold_keys(world, &[]);
    closed
}

pub(super) fn open(world: &mut World, canvas: acacia_core::Entity, selector: &str, modal: bool) -> Entity {
    let popup = node_index(world, canvas, selector);
    let open = if modal {
        acacia_ui_mount::try_presentation_open_modal
    } else {
        acacia_ui_mount::try_presentation_open_popup
    };
    with_canvas_mut(world, canvas, |world, state| {
        assert!(open(world, state, None, canvas, popup, None).unwrap());
    });
    settle_documents(world);
    ui_popup_placement_system(world);
    popup
}

fn nodes(records: Vec<(Entity, u64)>) -> Vec<Entity> {
    records.into_iter().map(|(node, _)| node).collect()
}

#[test]
fn a_listener_of_cancel_keeps_a_dialog_open_whatever_asked_it_to_close() {
    for (by, reason) in ASKS {
        let (mut world, canvas) = navigation_world(PAGE);
        let dialog = open(&mut world, canvas, "#dialog", true);
        cancel_next(&mut world, canvas, dialog, CANCEL, false);

        let from = cursor(&world);
        assert_eq!(ask(&mut world, canvas, by), [], "{by} was refused");
        assert_eq!(nodes(records(&world, from, CANCEL)), [dialog], "{by}");
        assert!(up(&world, canvas, dialog), "{by}");

        let from = cursor(&world);
        assert_eq!(ask(&mut world, canvas, by), [(dialog, reason)]);
        let [canceled, closed] = [CANCEL, CLOSE].map(|what| records(&world, from, what)[0].1);
        assert!(canceled < closed, "{by} is heard before the dialog closes");
        assert!(!up(&world, canvas, dialog), "{by}");
    }
}

#[test]
fn a_refused_escape_reaches_nothing_else() {
    let (mut world, canvas) = navigation_world(PAGE);
    let popover = open(&mut world, canvas, "#popover", false);
    let dialog = open(&mut world, canvas, "#dialog", false);
    cancel_next(&mut world, canvas, dialog, CANCEL, false);
    assert_eq!(ask(&mut world, canvas, "Escape"), []);
    assert!(up(&world, canvas, popover) && up(&world, canvas, dialog));
}

#[test]
fn a_canceled_escape_key_asks_no_dialog() {
    let (mut world, canvas) = navigation_world(PAGE);
    let dialog = open(&mut world, canvas, "#dialog", true);
    let focused = super::forms::focus(&mut world, canvas, "#cancel");
    cancel_next(&mut world, canvas, focused, KEYDOWN, false);
    let from = cursor(&world);
    assert_eq!(ask(&mut world, canvas, "Escape"), []);
    assert_eq!(records(&world, from, CANCEL), []);
    assert!(up(&world, canvas, dialog));
}

/// HTML §4.11.4: a popover closes on Escape and on a press away from it, and
/// has no `cancel` to refuse either with.
#[test]
fn escape_and_a_press_away_close_a_popover_without_asking_it() {
    for (by, reason) in &ASKS[..2] {
        let (mut world, canvas) = navigation_world(PAGE);
        let popover = open(&mut world, canvas, "#popover", false);
        cancel_next(&mut world, canvas, popover, CANCEL, false);
        let from = cursor(&world);
        assert_eq!(ask(&mut world, canvas, by), [(popover, *reason)]);
        assert_eq!(records(&world, from, CANCEL), []);
    }
}

#[test]
fn a_press_away_asks_only_the_dialog_in_front() {
    let (mut world, canvas) = navigation_world(PAGE);
    let behind = open(&mut world, canvas, "#dialog", false);
    let front = open(&mut world, canvas, "#second", false);
    assert_eq!(ask(&mut world, canvas, "away"), [(front, UIPopupReason::ClickAway)]);
    assert_eq!(ask(&mut world, canvas, "away"), [(behind, UIPopupReason::ClickAway)]);
}

#[test]
fn closedby_takes_effect_while_the_dialog_is_open() {
    let (mut world, canvas) = navigation_world(PAGE);
    let dialog = open(&mut world, canvas, "#dialog", true);
    let closed_by = |world: &mut World, value: Option<&str>| {
        with_canvas_mut(world, canvas, |world, state| match value {
            Some(value) => state.set_value_slot(world, dialog, "closedby", value),
            None => state.clear_value_slot(world, dialog, "closedby"),
        });
    };

    closed_by(&mut world, Some("none"));
    let from = cursor(&world);
    assert_eq!(ask(&mut world, canvas, "Escape"), []);
    assert_eq!(ask(&mut world, canvas, "away"), []);
    assert_eq!(records(&world, from, CANCEL), [], "nothing was asked");

    closed_by(&mut world, Some("closerequest"));
    assert_eq!(ask(&mut world, canvas, "away"), []);
    closed_by(&mut world, Some("any"));
    assert_eq!(ask(&mut world, canvas, "away"), [(dialog, UIPopupReason::ClickAway)]);

    open(&mut world, canvas, "#dialog", true);
    closed_by(&mut world, None);
    assert_eq!(
        ask(&mut world, canvas, "away"),
        [],
        "a modal dialog closes on request alone"
    );
    assert_eq!(ask(&mut world, canvas, "Escape"), [(dialog, UIPopupReason::Escape)]);
}

#[test]
fn request_close_asks_an_open_dialog_whatever_its_closedby() {
    let (mut world, canvas) = navigation_world(&PAGE.replace(r#"closedby="any""#, r#"closedby="none""#));
    let dialog = open(&mut world, canvas, "#dialog", true);
    assert_eq!(ask(&mut world, canvas, "#request"), [(dialog, UIPopupReason::Cancel)]);

    let from = cursor(&world);
    assert_eq!(ask(&mut world, canvas, "#outside"), []);
    assert_eq!(records(&world, from, CANCEL), [], "a closed dialog is asked nothing");
}
