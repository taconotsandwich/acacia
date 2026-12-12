//! `contextmenu` reaches the element a person asked about, by the gesture
//! the platform uses, before the menu the author gave that element opens.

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

fn anchor(world: &World, canvas: acacia_core::Entity, menu: u32) -> UiPopupAnchor {
    let store = world.resource::<UiDocumentStore>();
    store.get(canvas).unwrap().popups.entry(menu).unwrap().anchor
}

#[test]
fn a_secondary_press_reports_contextmenu_after_pointerdown_and_before_its_menu() {
    let (mut world, canvas) = page();
    let (opener, menu) = (node_index(&world, canvas, "#a"), node_index(&world, canvas, "#menu"));
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["RightButton"]);
    assert_eq!(addressed(&world, MENU), [(canvas, opener)]);
    let facts = menu_facts(&world);
    assert_eq!(
        (facts.button, [facts.window_x, facts.window_y]),
        (UiPointerButton::Secondary, [20.0, 10.0])
    );
    let asked = order_of(&world, MENU);
    assert!(order_of(&world, (UiEventId::Press, UiEventPhase::Start)) < asked);
    assert!(asked < order_of(&world, (UiEventId::Popup, UiEventPhase::Start)));
    settle(&mut world);
    assert!(up(&world, canvas, menu));
    assert_eq!(anchor(&world, canvas, menu), UiPopupAnchor::Point([20.0, 10.0]));

    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &[]);
    assert!(addressed(&world, MENU).is_empty(), "letting go asks for nothing more");
}

#[test]
fn where_menus_open_on_release_the_secondary_release_asks() {
    let (mut world, canvas) = page();
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .set_context_menu_on_press(false);
    let (opener, menu) = (node_index(&world, canvas, "#a"), node_index(&world, canvas, "#menu"));
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["RightButton"]);
    assert!(addressed(&world, MENU).is_empty());
    settle(&mut world);
    assert!(!up(&world, canvas, menu));

    report_pointer(&mut world, PRIMARY_WINDOW_ID, [22.0, 12.0], &[]);
    assert_eq!(addressed(&world, MENU), [(canvas, opener)]);
    assert!(order_of(&world, (UiEventId::Press, UiEventPhase::End)) < order_of(&world, MENU));
    settle(&mut world);
    assert!(up(&world, canvas, menu));
    assert_eq!(anchor(&world, canvas, menu), UiPopupAnchor::Point([22.0, 12.0]));
}

#[test]
fn an_element_refusing_menus_still_hears_contextmenu() {
    let (mut world, canvas) = page();
    let (keep, menu) = (
        node_index(&world, canvas, "#keep"),
        node_index(&world, canvas, "#c-menu"),
    );
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [170.0, 10.0], &["RightButton"]);
    assert_eq!(addressed(&world, MENU), [(canvas, keep)]);
    settle(&mut world);
    assert!(!up(&world, canvas, menu));
}

#[test]
fn the_context_menu_key_asks_about_the_focused_element() {
    let (mut world, canvas) = page();
    let (opener, menu) = (node_index(&world, canvas, "#a"), node_index(&world, canvas, "#menu"));
    let root = canvas_view_root(&world, canvas);

    // With nothing focused the key asks about the document.
    hold_keys(&mut world, &["ContextMenu"]);
    assert_eq!(addressed(&world, MENU), [(canvas, root)]);
    hold_keys(&mut world, &[]);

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
    assert_eq!(anchor(&world, canvas, menu), UiPopupAnchor::Element(opener));
}

fn canvas_view_root(world: &World, canvas: acacia_core::Entity) -> u32 {
    world.resource::<UiDocumentStore>().get(canvas).unwrap().view().root()
}
