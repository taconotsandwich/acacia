use acacia_ui_api::input_port::UIInputPointerFrame;
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;

const POINTER: UIPointerId = UIPointerId::new(1);

fn canvas() -> Entity {
    Entity::new(1, 1)
}

fn at(position: [f32; 2]) -> UIInputPointerFrame {
    UIInputPointerFrame {
        pointer: POINTER,
        position,
        ..UIInputPointerFrame::none_reported()
    }
}

/// A capture of a press at `origin` that asked for a menu with `menu`.
fn pressed(origin: [f32; 2], menu: Option<UIPointerButton>) -> UIPointerCapture {
    let mut captures = UIPointerCapture::new();
    let press = Press {
        disclosure: false,
        menu,
    };
    captures.take(
        PRIMARY_WINDOW_ID,
        &at(origin),
        canvas(),
        7,
        UIElementId::new(7, 1),
        press,
    );
    captures
}

#[test]
fn a_press_asking_for_a_menu_keeps_asking_while_it_stays_within_the_drag_slop() {
    // A macOS Control-click asks with the primary button and keeps to the
    // rule every secondary press keeps.
    for button in [UIPointerButton::Secondary, UIPointerButton::Primary] {
        let mut captures = pressed([10.0, 10.0], Some(button));
        assert_eq!(
            captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()),
            Some((button, true))
        );
        // Exactly the slop away is still within it.
        captures.travel(PRIMARY_WINDOW_ID, &[at([14.0, 10.0])]);
        assert_eq!(
            captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()),
            Some((button, true))
        );
        // Past it the press moved something; travelling on or coming back
        // does not undo that.
        for position in [[13.0, 13.0], [15.0, 10.0]] {
            captures.travel(PRIMARY_WINDOW_ID, &[at(position)]);
            assert_eq!(
                captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()),
                Some((button, false))
            );
        }
        captures.travel(PRIMARY_WINDOW_ID, &[at([10.0, 10.0])]);
        assert_eq!(
            captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()),
            Some((button, false))
        );
    }
}

#[test]
fn only_the_pressing_canvas_window_and_pointer_hear_the_press_ask() {
    let mut captures = pressed([0.0, 0.0], Some(UIPointerButton::Secondary));
    // Another window's pointer of the same number travels without moving it.
    let other = acacia_window::WindowId(PRIMARY_WINDOW_ID.0 + 1);
    captures.travel(other, &[at([40.0, 0.0])]);
    assert_eq!(
        captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()),
        Some((UIPointerButton::Secondary, true))
    );
    assert_eq!(captures.menu_on(other, POINTER, canvas()), None);
    assert_eq!(captures.menu_on(PRIMARY_WINDOW_ID, UIPointerId::new(2), canvas()), None);
    assert_eq!(captures.menu_on(PRIMARY_WINDOW_ID, POINTER, Entity::new(2, 1)), None);
}

#[test]
fn a_plain_press_or_one_a_gesture_took_asks_for_no_menu() {
    let captures = pressed([0.0, 0.0], None);
    assert_eq!(captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()), None);

    let mut captures = pressed([0.0, 0.0], Some(UIPointerButton::Secondary));
    captures.cancel(PRIMARY_WINDOW_ID, POINTER);
    assert_eq!(captures.menu_on(PRIMARY_WINDOW_ID, POINTER, canvas()), None);
}

#[test]
fn only_a_primary_press_asking_for_a_menu_is_no_click() {
    let asks = |menu| pressed([0.0, 0.0], menu).asks_instead_of_clicking(PRIMARY_WINDOW_ID, POINTER, canvas());
    assert!(asks(Some(UIPointerButton::Primary)), "a macOS Control-click");
    assert!(!asks(Some(UIPointerButton::Secondary)));
    assert!(!asks(None));
    // Travelling past the slop opens no menu, and is still no click.
    let mut captures = pressed([0.0, 0.0], Some(UIPointerButton::Primary));
    captures.travel(PRIMARY_WINDOW_ID, &[at([40.0, 0.0])]);
    assert!(captures.asks_instead_of_clicking(PRIMARY_WINDOW_ID, POINTER, canvas()));
}
