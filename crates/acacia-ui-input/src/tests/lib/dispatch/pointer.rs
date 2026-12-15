use super::*;

fn frame(down: Option<UIPointerButton>, up: Option<UIPointerButton>) -> UIInputPointerFrame {
    UIInputPointerFrame {
        down,
        up,
        ..UIInputPointerFrame::none_reported()
    }
}

#[test]
fn a_secondary_press_or_a_macos_control_click_asks_for_a_context_menu() {
    use UIPointerButton::{Auxiliary, Primary, Secondary};
    let none = UIActionModifiers::EMPTY;
    let control = UIActionModifiers::CONTROL;
    for macos in [false, true] {
        // The secondary press asks on every platform, held keys or not.
        for modifiers in [none, control] {
            assert_eq!(
                menu_button(&frame(Some(Secondary), None), modifiers, macos),
                Some(Secondary)
            );
        }
        // A release asks for nothing itself: the press it ends did.
        assert_eq!(menu_button(&frame(None, Some(Secondary)), none, macos), None);
        assert_eq!(menu_button(&frame(None, Some(Primary)), control, macos), None);
        // A plain primary or an auxiliary press never asks.
        assert_eq!(menu_button(&frame(Some(Primary), None), none, macos), None);
        assert_eq!(menu_button(&frame(Some(Auxiliary), None), control, macos), None);
    }
    // A Control-click asks on macOS alone, and only with Control by itself:
    // elsewhere Control with a click adds to a selection.
    assert_eq!(menu_button(&frame(Some(Primary), None), control, true), Some(Primary));
    assert_eq!(menu_button(&frame(Some(Primary), None), control, false), None);
    let control_shift = control.with(UIActionModifiers::SHIFT);
    assert_eq!(menu_button(&frame(Some(Primary), None), control_shift, true), None);
}
