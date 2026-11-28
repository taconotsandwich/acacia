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

use acacia_ui_mount::popup::UiPopupBehavior;

/// `#opener` and `#field` are the two focusable boxes a popup opens against.
/// `#dialog` and `#menu` are written parked out of the way, because a closed
/// popup is an ordinary box: where they sit closed must not be where a test
/// presses. Opened against their anchors they land at 0,20 and 0,80.
/// `#context` is the context menu of `#opener`.
const MODAL_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#opener { position: absolute; left: 0; top: 0; width: 60px; height: 20px; }
#field { position: absolute; left: 0; top: 60px; width: 60px; height: 20px; }
#dialog { position: absolute; left: 100px; top: 40px; width: 60px; height: 30px; }
#item { width: 60px; height: 30px; }
#menu { position: absolute; left: 100px; top: 0; width: 60px; height: 20px; }
</style></head><body>
  <div id="opener" focusable></div>
  <div id="field" focusable></div>
  <div id="dialog"><div id="item" focusable></div></div>
  <div id="menu"></div>
  <context-menu id="context" context-menu-for="opener"></context-menu>
</body></html>"#;

/// Where each box of [`MODAL_DOC`] is once its popup is up, and one place that
/// is bare body whether they are up or not.
const AT_OPENER: [f32; 2] = [30.0, 10.0];
const AT_FIELD: [f32; 2] = [30.0, 70.0];
const AT_DIALOG: [f32; 2] = [30.0, 35.0];
const AT_MENU: [f32; 2] = [30.0, 90.0];
const AT_NOTHING: [f32; 2] = [150.0, 90.0];

/// Open `selector` against `anchor` behaving as `behavior`, and settle the
/// document so the popup has a box to be pointed at. Nothing is routed: the
/// frame a test drives next is the first one that sees the popup, which is
/// where a person's first press after a menu opened lands too.
fn raise(
    world: &mut World,
    canvas: acacia_core::Entity,
    selector: &str,
    anchor: &str,
    behavior: UiPopupBehavior,
) -> u32 {
    let node = node_index(world, canvas, selector);
    let against = node_index(world, canvas, anchor);
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas is mounted")
        .open_popup(node, UiPopupAnchor::Element(against), BELOW, behavior);
    settle_documents(world);
    ui_popup_placement_system(world);
    node
}

/// Put the pointer at `position` holding nothing, and route that frame.
fn hover_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &[]);
}

/// Whether `node` is still projected on `canvas`.
fn up(world: &World, canvas: acacia_core::Entity, node: u32) -> bool {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .popups
        .is_open(node)
}

/// What `canvas` says the pointer is over.
fn over(world: &World, canvas: acacia_core::Entity) -> Option<u32> {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .hovered_node
}

/// Every popup this frame said had closed, and why.
fn closed(world: &World) -> Vec<(u32, acacia_ui_api::UiPopupReason)> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Popup, UiEventPhase::End))
        .map(|record| {
            let acacia_ui_api::UiActionPayloadData::Popup(closed) = record
                .event
                .payload
                .data()
                .expect("a published close should decode")
            else {
                panic!("a close must carry a close payload");
            };
            (record.node, closed.reason)
        })
        .collect()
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
        UiPopupBehavior::modal(),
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
        .resource_mut::<UiDocumentStore>()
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
        UiPopupBehavior::menu(),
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
        UiPopupBehavior::menu(),
    );

    press_at(&mut world, AT_NOTHING);
    assert!(
        !up(&world, canvas, menu),
        "a press away from a menu closes it"
    );
    assert_eq!(
        closed(&world),
        vec![(menu, acacia_ui_api::UiPopupReason::ClickAway)],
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
        UiPopupBehavior::menu(),
    );

    press_at(&mut world, AT_MENU);
    assert!(
        up(&world, canvas, menu),
        "choosing something on a menu must not close the menu under the press"
    );
    assert_eq!(closed(&world), Vec::new(), "so nothing has closed at all");
}

#[test]
fn a_press_away_from_a_menu_closes_it_and_reaches_nothing_else() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let opener = node_index(&world, canvas, "#opener");
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UiPopupBehavior::menu(),
    );

    press_at(&mut world, AT_OPENER);
    assert!(
        !up(&world, canvas, menu),
        "a press away from a menu closes it"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Press, UiEventPhase::Start)),
        Vec::new(),
        "and the press that closed it reached nothing under it"
    );
    assert_eq!(focused(&world, canvas), None, "nor moved focus there");
    assert_eq!(
        over(&world, canvas),
        Some(opener),
        "while the pointer stays over what it is over"
    );
}

#[test]
fn a_secondary_press_away_from_a_menu_raises_no_menu_of_its_own() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let context = node_index(&world, canvas, "#context");
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UiPopupBehavior::menu(),
    );

    report_pointer(&mut world, PRIMARY_WINDOW_ID, AT_OPENER, &["RightButton"]);
    assert!(
        !up(&world, canvas, menu),
        "a right press away from a menu closes it"
    );
    assert!(
        !up(&world, canvas, context),
        "and opens nothing, not even the context menu of what it landed on"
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
        UiPopupBehavior::menu(),
    );

    press_at(&mut world, AT_FIELD);
    assert!(
        up(&world, canvas, menu),
        "pressing what a menu was opened from is no press away from it"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Press, UiEventPhase::Start)),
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
        UiPopupBehavior::modal(),
    );

    press_at(&mut world, AT_FIELD);
    assert!(
        up(&world, canvas, dialog),
        "a dialog is answered rather than pressed away from"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Press, UiEventPhase::Start)),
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
        UiPopupBehavior::modal(),
    );

    press_at(&mut world, AT_DIALOG);
    assert_eq!(
        addressed(&world, (UiEventId::Press, UiEventPhase::Start)),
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
        UiPopupBehavior::modal(),
    );
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UiPopupBehavior::menu(),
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
pub(in crate::systems) fn escape_closes_the_topmost_popup_that_asked_for_it() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let dialog = raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UiPopupBehavior::modal(),
    );
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UiPopupBehavior::menu(),
    );

    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        closed(&world),
        vec![(menu, acacia_ui_api::UiPopupReason::Escape)],
        "one press of Escape closes the one popup on top"
    );
    assert!(up(&world, canvas, dialog), "and no more than that");

    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        closed(&world),
        vec![(dialog, acacia_ui_api::UiPopupReason::Escape)],
        "the next press closes what is now on top"
    );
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
        UiPopupBehavior::modal(),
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
