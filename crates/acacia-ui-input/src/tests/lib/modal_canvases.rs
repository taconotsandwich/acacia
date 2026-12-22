//! What a modal dialog does to the other canvases of its window: those behind
//! it let go of focus and take none until it closes, and the one that had
//! focus gets it back.

use super::close_requests::open;
use super::forms::focus;
use super::*;

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
input, button { display: block; width: 100px; height: 20px; }
dialog { position: absolute; left: 0; top: 50px; width: 100px; height: 40px; margin: 0; padding: 0; }
</style></head><body><input id="name" value="hello"><button id="other">Other</button>
<dialog id="dialog"><button id="ok">OK</button><button id="no">No</button></dialog></body></html>"#;

/// Route a frame nobody does anything in.
fn idle(world: &mut World) {
    hold_keys(world, &[]);
}

/// Press Escape, and let go of it in the frame after.
fn escape(world: &mut World) {
    tap_key(world, &[], "Escape");
}

/// Focus `selector` of `canvas`, and route the frame that settles it.
fn focus_and_settle(world: &mut World, canvas: acacia_core::Entity, selector: &str) -> Entity {
    let node = focus(world, canvas, selector);
    idle(world);
    assert_eq!(focused(world, canvas), Some(node));
    node
}

/// Close `dialog` the way a script does.
fn close(world: &mut World, canvas: acacia_core::Entity, dialog: Entity) {
    with_canvas_mut(world, canvas, |world, state| {
        assert!(acacia_ui_mount::try_presentation_close_popup(world, state, None, canvas, dialog).unwrap());
    });
}

fn open_and_settle(world: &mut World, canvas: acacia_core::Entity, modal: bool) -> Entity {
    let dialog = open(world, canvas, "#dialog", modal);
    idle(world);
    dialog
}

#[test]
fn focus_comes_back_to_the_canvas_a_modal_dialog_took_it_from() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    let name = focus_and_settle(&mut world, behind, "#name");
    select_text(&mut world, behind, name, 1, 3);
    let selected = focused_selection(&world, behind);
    let ok = node_index(&world, front, "#ok");

    open_and_settle(&mut world, front, true);
    assert_eq!((focused(&world, front), focused(&world, behind)), (Some(ok), None));

    hold_keys(&mut world, &["Escape"]);
    idle(&mut world);
    assert_eq!((focused(&world, front), focused(&world, behind)), (None, Some(name)));
    assert_eq!(focused_selection(&world, behind), selected);
}

#[test]
fn focus_a_dialog_hands_to_another_canvas_is_heard_there() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    let name = focus_and_settle(&mut world, behind, "#name");
    let dialog = open_and_settle(&mut world, front, true);

    close(&mut world, front, dialog);
    idle(&mut world);
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::Start)),
        [(behind, name)]
    );
}

#[test]
fn nothing_behind_a_modal_dialog_takes_focus() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    open_and_settle(&mut world, front, true);
    let [ok, no] = ["#ok", "#no"].map(|button| node_index(&world, front, button));

    for landed in [no, ok] {
        tap_key(&mut world, &[], "Tab");
        assert_eq!((focused(&world, front), focused(&world, behind)), (Some(landed), None));
    }
    click_at(&mut world, [20.0, 10.0]);
    assert_eq!((focused(&world, front), focused(&world, behind)), (Some(ok), None));

    let name = focus(&mut world, behind, "#name");
    idle(&mut world);
    assert_eq!((focused(&world, front), focused(&world, behind)), (Some(ok), None));
    escape(&mut world);
    assert_eq!(
        focused(&world, behind),
        Some(name),
        "what a script focused meanwhile has focus once the dialog is gone"
    );
}

#[test]
fn a_dialog_that_is_not_modal_leaves_the_canvas_behind_its_focus() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    let name = focus_and_settle(&mut world, behind, "#name");
    open_and_settle(&mut world, front, false);
    assert_eq!((focused(&world, front), focused(&world, behind)), (None, Some(name)));

    let other = focus_and_settle(&mut world, behind, "#other");
    assert_eq!(focused(&world, behind), Some(other));
}

#[test]
fn dialogs_on_two_canvases_hand_focus_back_one_at_a_time() {
    let (mut world, front, middle) = stacked_canvases(PAGE);
    let back = mount_routed_canvas(&mut world, PAGE, PRIMARY_WINDOW_ID, -2);
    settle_documents(&mut world);
    let canvases = [front, middle, back];
    let held = |world: &World| canvases.map(|canvas| focused(world, canvas));

    let name = focus_and_settle(&mut world, back, "#name");
    open_and_settle(&mut world, middle, true);
    let no = focus_and_settle(&mut world, middle, "#no");
    open_and_settle(&mut world, front, true);
    let ok = node_index(&world, front, "#ok");
    assert_eq!(held(&world), [Some(ok), None, None]);

    escape(&mut world);
    assert_eq!(held(&world), [None, Some(no), None]);
    escape(&mut world);
    assert_eq!(held(&world), [None, None, Some(name)]);
}

#[test]
fn focus_moved_as_the_dialog_closes_stays_where_it_went() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    focus_and_settle(&mut world, behind, "#name");
    let dialog = open_and_settle(&mut world, front, true);
    close(&mut world, front, dialog);
    let other = focus_and_settle(&mut world, front, "#other");
    assert_eq!((focused(&world, front), focused(&world, behind)), (Some(other), None));

    with_canvas_mut(&mut world, front, |world, state| {
        assert!(acacia_ui_mount::presentation::clear_presentation_focus(
            world, state, None, front
        ));
    });
    idle(&mut world);
    assert_eq!(
        (focused(&world, front), focused(&world, behind)),
        (None, None),
        "a canvas forgets focus somebody has moved on from"
    );
}

#[test]
fn an_element_disabled_behind_a_dialog_is_not_given_focus_back() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    let name = focus_and_settle(&mut world, behind, "#name");
    open_and_settle(&mut world, front, true);
    with_canvas_mut(&mut world, behind, |world, state| {
        state.set_value_slot(world, name, "disabled", "");
    });
    escape(&mut world);
    assert_eq!((focused(&world, front), focused(&world, behind)), (None, None));
}

#[test]
fn a_canvas_in_front_of_a_dialog_keeps_taking_focus() {
    let (mut world, front, behind) = stacked_canvases(PAGE);
    open_and_settle(&mut world, behind, true);
    let ok = node_index(&world, behind, "#ok");
    assert_eq!((focused(&world, front), focused(&world, behind)), (None, Some(ok)));
    let name = focus_and_settle(&mut world, front, "#name");
    assert_eq!((focused(&world, front), focused(&world, behind)), (Some(name), None));
}

/// A subtree written as a modal scope takes the window's focus as a dialog
/// does, so it hands it back as one.
#[test]
fn focus_comes_back_to_the_canvas_a_written_modal_scope_took_it_from() {
    let (mut world, front, behind, page) = stacked_with_focus_behind(false);
    let dialog = node_index(&world, front, "#dialog");
    let ok = node_index(&world, front, "#ok");
    show(&mut world, front, dialog, true);
    assert_eq!((focused(&world, front), focused(&world, behind)), (Some(ok), None));
    show(&mut world, front, dialog, false);
    assert_eq!((focused(&world, front), focused(&world, behind)), (None, Some(page)));
}
