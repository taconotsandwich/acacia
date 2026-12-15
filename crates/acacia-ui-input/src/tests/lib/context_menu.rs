//! `contextmenu` reaches the element a person asked about as the button
//! that asked comes up, on every platform, before the menu the author gave
//! that element opens. A press that travelled past the drag slop moved
//! something instead, and asks for no menu; the keyboard asks at once.

use super::*;
use crate::test_support::popup_authored::{page, settle};
use acacia_ui_api::UiPointerButton;

const MENU: (UiEventId, UiEventPhase) = (UiEventId::ContextMenu, UiEventPhase::End);

/// The facts this frame's `contextmenu` carried.
fn menu_facts(world: &World) -> acacia_ui_api::UiPointerFacts {
    let queue = world.resource::<acacia_events::EngineEventQueue>();
    let actions = queue.current_frame_ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == MENU)
        .unwrap_or_else(|| panic!("contextmenu expected, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        Ok(UiActionPayloadData::Pointer(facts)) => facts,
        other => panic!("contextmenu carries pointer facts, got {other:?}"),
    }
}

/// Where in this frame's actions the first of `kind` is.
fn order_of(world: &World, kind: (UiEventId, UiEventPhase)) -> usize {
    let kinds = frame_kinds(world);
    kinds
        .iter()
        .position(|seen| *seen == kind)
        .unwrap_or_else(|| panic!("{kind:?} expected in {kinds:?}"))
}

fn anchor(world: &World, canvas: acacia_core::Entity, menu: u32) -> UIPopupAnchor {
    let store = world.resource::<UIDocumentStore>();
    store.get(canvas).unwrap().popups.entry(menu).unwrap().anchor
}

/// Report the cursor at `position` holding `buttons`, with Control held
/// throughout.
fn report_with_control(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
    window_keys(world, PRIMARY_WINDOW_ID, &["ControlLeft"]);
    route_frame(world);
}

#[test]
fn a_secondary_release_reports_contextmenu_after_pointerup_and_before_its_menu() {
    let (mut world, canvas) = page();
    let (opener, menu) = (node_index(&world, canvas, "#a"), node_index(&world, canvas, "#menu"));
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["RightButton"]);
    assert!(addressed(&world, MENU).is_empty(), "the press alone asks for nothing");
    settle(&mut world);
    assert!(!up(&world, canvas, menu));

    // Within the drag slop of the press the release still asks.
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [22.0, 12.0], &[]);
    assert_eq!(addressed(&world, MENU), [(canvas, opener)]);
    let facts = menu_facts(&world);
    assert_eq!(
        (facts.button, [facts.window_x, facts.window_y]),
        (UiPointerButton::Secondary, [22.0, 12.0])
    );
    let asked = order_of(&world, MENU);
    assert!(order_of(&world, (UiEventId::Press, UiEventPhase::End)) < asked);
    assert!(asked < order_of(&world, (UiEventId::Popup, UiEventPhase::Start)));
    settle(&mut world);
    assert!(up(&world, canvas, menu));
    assert_eq!(anchor(&world, canvas, menu), UIPopupAnchor::Point([22.0, 12.0]));

    report_pointer(&mut world, PRIMARY_WINDOW_ID, [22.0, 12.0], &[]);
    assert!(addressed(&world, MENU).is_empty(), "nothing more asks once it is up");
}

#[test]
fn a_secondary_press_dragged_past_the_slop_asks_for_no_menu() {
    let (mut world, canvas) = page();
    let menu = node_index(&world, canvas, "#menu");
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [30.0, 10.0], &["RightButton"]);
    // Coming back before letting go does not undo the drag.
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &[]);
    assert_eq!(
        addressed(&world, (UiEventId::Press, UiEventPhase::End)).len(),
        1,
        "the press still ends"
    );
    assert!(addressed(&world, MENU).is_empty());
    settle(&mut world);
    assert!(!up(&world, canvas, menu));

    // The next press measures from where it went down.
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [30.0, 10.0], &[]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [30.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [30.0, 10.0], &[]);
    assert_eq!(addressed(&world, MENU).len(), 1);
}

#[test]
fn a_control_click_asks_for_a_menu_on_its_release_only_on_macos() {
    let (mut world, canvas) = page();
    let (opener, menu) = (node_index(&world, canvas, "#a"), node_index(&world, canvas, "#menu"));
    let click = (UiEventId::Click, UiEventPhase::End);
    report_with_control(&mut world, [20.0, 10.0], &[]);
    report_with_control(&mut world, [20.0, 10.0], &["LeftButton"]);
    assert!(addressed(&world, MENU).is_empty(), "the press alone asks for nothing");
    report_with_control(&mut world, [20.0, 10.0], &[]);
    if cfg!(target_os = "macos") {
        assert_eq!(addressed(&world, MENU), [(canvas, opener)]);
        assert!(addressed(&world, click).is_empty(), "it asks instead of clicking");
        settle(&mut world);
        assert!(up(&world, canvas, menu));
    } else {
        // Elsewhere Control with a click adds to a selection: it clicks.
        assert!(addressed(&world, MENU).is_empty());
        assert_eq!(addressed(&world, click), [(canvas, opener)]);
    }
}

#[test]
fn an_element_refusing_menus_still_hears_contextmenu() {
    let (mut world, canvas) = page();
    let (keep, menu) = (
        node_index(&world, canvas, "#keep"),
        node_index(&world, canvas, "#c-menu"),
    );
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [170.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [170.0, 10.0], &[]);
    assert_eq!(addressed(&world, MENU), [(canvas, keep)]);
    settle(&mut world);
    assert!(!up(&world, canvas, menu));
}

#[test]
fn the_context_menu_key_asks_about_the_focused_element() {
    let (mut world, canvas) = page();
    let (opener, menu) = (node_index(&world, canvas, "#a"), node_index(&world, canvas, "#menu"));
    let root = canvas_view_root(&world, canvas);

    // With nothing focused the key asks about the document, as it goes down.
    hold_keys(&mut world, &["ContextMenu"]);
    assert_eq!(addressed(&world, MENU), [(canvas, root)]);
    hold_keys(&mut world, &[]);
    assert!(
        addressed(&world, MENU).is_empty(),
        "letting the key go asks for nothing"
    );

    tab_key(&mut world);
    hold_keys(&mut world, &["ContextMenu"]);
    assert_eq!(addressed(&world, MENU), [(canvas, opener)]);
    let facts = menu_facts(&world);
    assert_eq!(
        (facts.pointer, facts.button, facts.click_count),
        (acacia_ui_api::UiPointerId::ZERO, UiPointerButton::None, 1)
    );
    assert_eq!([facts.window_x, facts.window_y], [25.0, 10.0], "the middle of #a");
    settle(&mut world);
    assert!(up(&world, canvas, menu));
    assert_eq!(anchor(&world, canvas, menu), UIPopupAnchor::Element(opener));

    // Shift+F10 asks the same, as it goes down.
    let (mut world, canvas) = page();
    let opener = node_index(&world, canvas, "#a");
    tab_key(&mut world);
    hold_keys(&mut world, &["ShiftLeft", "F10"]);
    assert_eq!(addressed(&world, MENU), [(canvas, opener)]);
}

fn canvas_view_root(world: &World, canvas: acacia_core::Entity) -> u32 {
    world.resource::<UIDocumentStore>().get(canvas).unwrap().view().root()
}
