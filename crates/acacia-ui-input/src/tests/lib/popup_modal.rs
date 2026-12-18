// -----------------------------------------------------------------------
// What a popup owns while it is up, and what closes it.
//
// A menu takes away only the press that closes it: the pointer still hovers
// past it, and a press away from it makes it go and reaches nothing else. A
// modal dialog takes everything away: while it is up nothing behind it is
// hovered, pressed or focused, and the focus it borrowed goes back where it
// came from the moment it closes. Both are the same manager told three
// things, so what is pinned here is the three things rather than two widgets.
// -----------------------------------------------------------------------

use acacia_ui_mount::popup::UIPopupBehavior;

/// Where each box of [`MODAL_DOC`] is once its popup is up, and one place that
/// is bare body whether they are up or not.
const AT_OPENER: [f32; 2] = [30.0, 10.0];
const AT_FIELD: [f32; 2] = [30.0, 70.0];
const AT_DIALOG: [f32; 2] = [30.0, 35.0];
const AT_MENU: [f32; 2] = [30.0, 90.0];
const AT_NOTHING: [f32; 2] = [150.0, 90.0];

/// What `canvas` says the pointer is over.
fn over(world: &World, canvas: acacia_core::Entity) -> Option<u32> {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .hovered_node
}

#[test]
fn a_modal_popup_keeps_the_pointer_off_what_it_covers() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let opener = node_index(&world, canvas, "#opener");

    hover_at(&mut world, AT_OPENER);
    assert_eq!(
        over(&world, canvas),
        Some(opener),
        "with nothing up the pointer is over what it is over"
    );

    let dialog = raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );
    hover_at(&mut world, AT_OPENER);
    assert_eq!(
        over(&world, canvas),
        None,
        "a modal popup takes everything behind it away, hovering included"
    );

    hover_at(&mut world, AT_DIALOG);
    assert_eq!(
        over(&world, canvas),
        Some(node_index(&world, canvas, "#item")),
        "and leaves what is inside it exactly as reachable as before"
    );

    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas is mounted")
        .close_popup(dialog);
    hover_at(&mut world, AT_OPENER);
    assert_eq!(
        over(&world, canvas),
        Some(opener),
        "and gives it back when it goes"
    );
}

#[test]
fn a_popup_that_is_not_modal_takes_nothing_away() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let opener = node_index(&world, canvas, "#opener");
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    hover_at(&mut world, AT_OPENER);
    assert_eq!(
        over(&world, canvas),
        Some(opener),
        "a menu is drawn over the page without owning it"
    );
    assert!(
        up(&world, canvas, menu),
        "and travelling across the page is not pressing away from the menu"
    );
}

#[test]
fn a_press_away_from_a_menu_closes_it_and_says_why() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    press_at(&mut world, AT_NOTHING);
    assert!(
        !up(&world, canvas, menu),
        "a press away from a menu closes it"
    );
    assert_eq!(
        closed(&world),
        vec![(menu, acacia_ui_api::UIPopupReason::ClickAway)],
        "and the close says it was pressed away from"
    );
}

#[test]
fn a_press_on_a_popup_is_not_a_press_away_from_it() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    press_at(&mut world, AT_MENU);
    assert!(
        up(&world, canvas, menu),
        "choosing something on a menu must not close the menu under the press"
    );
    assert_eq!(closed(&world), Vec::new(), "so nothing has closed at all");
}

#[test]
fn a_press_away_from_a_menu_closes_it_and_passes_through() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let opener = node_index(&world, canvas, "#opener");
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    press_at(&mut world, AT_OPENER);
    assert!(
        !up(&world, canvas, menu),
        "a press away from a non-modal light-dismiss menu closes it"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        vec![(canvas, opener)],
        "the outside press passes through to the underlying control"
    );
    assert_eq!(
        focused(&world, canvas),
        Some(opener),
        "and moves pointer focus to the pressed button"
    );
    release_at(&mut world, AT_OPENER);
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(canvas, opener)],
        "and releasing on the underlying button clicks it"
    );
    assert_eq!(
        over(&world, canvas),
        Some(opener),
        "while the pointer stays over what it is over"
    );
}

#[test]
fn a_secondary_press_away_from_a_menu_closes_it_and_its_release_opens_the_new_context_menu() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let context = node_index(&world, canvas, "#context");
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    report_pointer(&mut world, PRIMARY_WINDOW_ID, AT_OPENER, &["RightButton"]);
    assert!(
        !up(&world, canvas, menu),
        "a right press away from a non-modal menu closes it"
    );
    assert!(!up(&world, canvas, context), "the press alone opens nothing");
    report_pointer(&mut world, PRIMARY_WINDOW_ID, AT_OPENER, &[]);
    assert!(
        up(&world, canvas, context),
        "its release opens the context menu for what was right-clicked underneath"
    );
}

#[test]
fn a_press_on_what_opened_a_menu_reaches_it_and_keeps_the_menu() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let field = node_index(&world, canvas, "#field");
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    press_at(&mut world, AT_FIELD);
    assert!(
        up(&world, canvas, menu),
        "pressing what a menu was opened from is no press away from it"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        vec![(canvas, field)],
        "and what it was opened from still hears the press"
    );
}

#[test]
fn a_press_away_from_a_modal_dialog_reaches_nothing_and_closes_nothing() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let dialog = raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );

    press_at(&mut world, AT_FIELD);
    assert!(
        up(&world, canvas, dialog),
        "a dialog is answered rather than pressed away from"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        Vec::new(),
        "and the press it swallowed reached nothing behind it"
    );
    assert_eq!(
        focused(&world, canvas),
        Some(node_index(&world, canvas, "#item")),
        "nor did it move focus out of the dialog"
    );
}

#[test]
fn a_press_inside_a_modal_popup_still_reaches_it() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );

    press_at(&mut world, AT_DIALOG);
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        vec![(canvas, node_index(&world, canvas, "#item"))],
        "what a modal owns it owns entirely, presses included"
    );
}

#[test]
fn a_popup_that_does_not_dismiss_keeps_the_ones_under_it_open() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let dialog = raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    press_at(&mut world, AT_NOTHING);
    assert!(
        !up(&world, canvas, menu),
        "the menu on top of the dialog was pressed away from"
    );
    assert!(
        up(&world, canvas, dialog),
        "and the dialog under it is a lid rather than a hole: the press stopped there"
    );
}

#[test]
pub(crate) fn escape_closes_the_topmost_popup_that_asked_for_it() {
    crate::test_support::escape_closes_the_topmost_popup_that_asked_for_it();
}

#[test]
fn a_modal_popup_takes_focus_and_gives_it_back_where_it_found_it() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let opener = node_index(&world, canvas, "#opener");

    click_at(&mut world, AT_OPENER);
    assert_eq!(
        focused(&world, canvas),
        Some(opener),
        "focus starts where the person put it"
    );

    raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );
    hold_keys(&mut world, &[]);
    assert_eq!(
        focused(&world, canvas),
        Some(node_index(&world, canvas, "#item")),
        "a modal popup is a focus trap, so it takes the keys when it opens"
    );

    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        focused(&world, canvas),
        Some(opener),
        "and hands them back where it took them from, in the frame that closed it"
    );
}

const DIALOG_FIELD_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#opener { position: absolute; left: 0; top: 0; width: 80px; height: 24px; }
#outside { position: absolute; left: 0; top: 30px; width: 120px; height: 24px; }
#dialog { position: absolute; left: 20px; top: 70px; width: 160px; height: 60px; }
#inside { width: 120px; height: 24px; }
</style></head><body>
  <button id="opener" command="--opener"></button>
  <input id="outside" type="text" value="outside">
  <button id="shortcut" command="--shortcut" aria-keyshortcuts="Escape"></button>
  <dialog id="dialog"><input id="inside" type="text" value="inside"></dialog>
</body></html>"#;

#[test]
fn escape_with_focused_field_in_open_dialog_closes_dialog_without_cancelling_field() {
    let (mut world, entity) = navigation_world(DIALOG_FIELD_DOC);
    let dialog = raise(&mut world, entity, "#dialog", "#opener", UIPopupBehavior::modal());
    let inside = node_index(&world, entity, "#inside");
    hold_keys(&mut world, &[]);
    assert_eq!(focused(&world, entity), Some(inside));

    hold_keys(&mut world, &["Escape"]);
    assert!(!up(&world, entity, dialog), "Escape closes the open dialog");
    assert_eq!(
        closed(&world),
        vec![(dialog, acacia_ui_api::UIPopupReason::Escape)],
        "the dialog reports Escape dismissal"
    );
    assert!(
        addressed(&world, (UIEventId::Submit, UIEventPhase::Cancel)).is_empty(),
        "Escape routed to the dialog must not also cancel the field"
    );
    assert!(
        commands(&world).is_empty(),
        "Escape routed to the dialog must not also fire an Escape shortcut"
    );
}

#[test]
fn escape_during_ime_composition_only_ends_composition_and_keeps_dialog_open() {
    use acacia_window::WindowTextEvent;

    let (mut world, entity) = navigation_world(DIALOG_FIELD_DOC);
    let dialog = raise(&mut world, entity, "#dialog", "#opener", UIPopupBehavior::modal());
    let inside = node_index(&world, entity, "#inside");
    hold_keys(&mut world, &[]);
    assert_eq!(focused(&world, entity), Some(inside));

    text_event_frame(
        &mut world,
        [40.0, 82.0],
        [WindowTextEvent::CompositionUpdated {
            text: "にほん".to_owned(),
            selection: None,
        }],
    );
    assert!(canvas(&world, entity).composition().is_some());

    hold_keys(&mut world, &["Escape"]);
    assert!(
        canvas(&world, entity).composition().is_none(),
        "Escape ends the active IME composition"
    );
    assert!(up(&world, entity, dialog), "Escape during composition keeps the dialog open");
    assert!(
        addressed(&world, (UIEventId::Submit, UIEventPhase::Cancel)).is_empty(),
        "Escape during composition must not also cancel the field"
    );
    assert!(
        commands(&world).is_empty(),
        "Escape during composition must not fire an Escape shortcut"
    );

    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["Escape"]);
    assert!(
        !up(&world, entity, dialog),
        "a second Escape after composition ended closes the dialog"
    );
    assert_eq!(closed(&world), vec![(dialog, acacia_ui_api::UIPopupReason::Escape)]);
}

#[test]
fn escape_with_no_dialog_cancels_focused_field_edit() {
    let (mut world, entity) = navigation_world(DIALOG_FIELD_DOC);
    let outside = node_index(&world, entity, "#outside");
    click_at(&mut world, [40.0, 42.0]);
    assert_eq!(focused(&world, entity), Some(outside));

    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        addressed(&world, (UIEventId::Submit, UIEventPhase::Cancel)),
        vec![(entity, outside)],
        "with no open dialog Escape cancels the focused field edit"
    );
    assert!(
        commands(&world).is_empty(),
        "Escape consumed by a field cancel must not also fire an Escape shortcut"
    );
}
