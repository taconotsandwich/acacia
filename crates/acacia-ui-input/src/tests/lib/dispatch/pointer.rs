use super::*;

fn frame(down: Option<UiPointerButton>, up: Option<UiPointerButton>) -> UiInputPointerFrame {
    UiInputPointerFrame {
        down,
        up,
        ..UiInputPointerFrame::none_reported()
    }
}

#[test]
fn the_platform_decides_which_press_or_release_asks_for_a_context_menu() {
    use UiPointerButton::{Primary, Secondary};
    let none = UiActionModifiers::EMPTY;
    let control = UiActionModifiers::CONTROL;
    for macos in [false, true] {
        // Where menus open on press the secondary press asks, and where they
        // open on release its release does.
        assert_eq!(
            menu_button(&frame(Some(Secondary), None), none, true, macos),
            Some(Secondary)
        );
        assert_eq!(menu_button(&frame(None, Some(Secondary)), none, true, macos), None);
        assert_eq!(menu_button(&frame(Some(Secondary), None), none, false, macos), None);
        assert_eq!(
            menu_button(&frame(None, Some(Secondary)), none, false, macos),
            Some(Secondary)
        );
        // A plain primary press or release never asks.
        assert_eq!(menu_button(&frame(Some(Primary), None), none, true, macos), None);
        assert_eq!(menu_button(&frame(None, Some(Primary)), control, false, macos), None);
    }
    // A Control-click asks on macOS alone, and only with Control by itself.
    for on_press in [false, true] {
        assert_eq!(
            menu_button(&frame(Some(Primary), None), control, on_press, true),
            Some(Primary)
        );
        assert_eq!(menu_button(&frame(Some(Primary), None), control, on_press, false), None);
    }
    let control_shift = control.with(UiActionModifiers::SHIFT);
    assert_eq!(
        menu_button(&frame(Some(Primary), None), control_shift, true, true),
        None
    );
}
