use acacia_input_core::cursor::{CursorState, WindowCursorImage};

use super::*;
use crate::engine::InputState;
use crate::ui_bridge::UIWindowContextClaim;

const WINDOW: u64 = 0;

fn every_pointer_capability() -> PointerCapabilities {
    PointerCapabilities {
        visibility: true,
        icons: true,
        locked: true,
        confined: true,
        click_through: true,
        custom_images: true,
    }
}

/// Ask for `icon` as a script does, on a pointer that can show any shape.
fn set_icon(input: &mut Input, icon: CursorIcon) {
    let checked = check_set_cursor_icon(every_pointer_capability(), icon).expect("the pointer takes every shape");
    apply_set_cursor_icon(input, WINDOW, checked);
}

/// What the requests on `input` resolve to for the window since the last
/// call, or nothing when its cursor did not change.
fn resolved(input: &mut Input, cursor: &mut CursorState) -> Vec<(u64, CursorIcon, Option<WindowCursorImage>)> {
    InputState::of_mut(input).resolve_window_cursors(cursor, true);
    cursor.take_window_appearances()
}

/// The UI's claim on the window's pointer: `icon` when an element under the
/// pointer asks for one, none when the pointer is over nothing that does.
fn ui_claims(input: &mut Input, icon: Option<CursorIcon>) {
    InputState::of_mut(input).apply_ui_context_claims(&[UIWindowContextClaim {
        window: WINDOW,
        owns_pointer: icon.is_some(),
        cursor_request: icon.map(CursorRequest::Icon),
        ..Default::default()
    }]);
}

/// The script's shape is one request among the window's: the UI's outranks
/// it while an element owns the pointer, and it shows again once none does.
#[test]
fn a_scripts_shape_yields_to_the_ui_and_returns_after_it() {
    let mut input = Input::new();
    let mut cursor = CursorState::new();

    set_icon(&mut input, CursorIcon::Crosshair);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Crosshair, None)]
    );

    ui_claims(&mut input, Some(CursorIcon::Pointer));
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Pointer, None)],
        "an element that owns the pointer decides its shape"
    );

    set_icon(&mut input, CursorIcon::Grab);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![],
        "a script cannot take the pointer from the UI by asking again"
    );

    ui_claims(&mut input, None);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Grab, None)],
        "the script's last request stood while the UI held the pointer"
    );
}

/// `Hidden` is a request like any other shape: it hides the pointer while it
/// wins and the UI shows one over it.
#[test]
fn a_hidden_pointer_shows_over_the_ui_that_asks_for_a_shape() {
    let mut input = Input::new();
    let mut cursor = CursorState::new();

    set_icon(&mut input, CursorIcon::Hidden);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Hidden, None)]
    );

    ui_claims(&mut input, Some(CursorIcon::Text));
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Text, None)]
    );

    ui_claims(&mut input, None);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Hidden, None)]
    );
}

/// The default shape withdraws the script's request rather than making one,
/// so it also takes back a picture the script set.
#[test]
fn the_default_shape_gives_the_pointer_back() {
    let mut input = Input::new();
    let mut cursor = CursorState::new();

    set_icon(&mut input, CursorIcon::Wait);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Wait, None)]
    );
    set_icon(&mut input, CursorIcon::Default);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Default, None)]
    );

    let picture = WindowCursorImage::new(vec![255; 4].into(), 1, 1, [0, 0]).expect("a showable picture");
    InputState::of_mut(&mut input).set_script_cursor_request(
        WINDOW,
        Some(CursorRequest::Image {
            image: picture.clone(),
            fallback: CursorIcon::Default,
        }),
    );
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Default, Some(picture))]
    );
    set_icon(&mut input, CursorIcon::Default);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Default, None)],
        "a shape and a picture share the script's one request"
    );
}

/// A shape is asked of one window and leaves the others' pointers alone.
#[test]
fn a_shape_is_asked_of_one_window() {
    let mut input = Input::new();
    let mut cursor = CursorState::new();
    InputState::of_mut(&mut input).register_cursor_window(5);
    resolved(&mut input, &mut cursor);

    set_icon(&mut input, CursorIcon::Move);
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Move, None)]
    );
    assert_eq!(
        cursor.window_appearance(5).map(|state| state.icon),
        Some(CursorIcon::Default)
    );
}

/// A pointer is asked only for what its platform does: the default shape
/// always, hiding where the platform hides a pointer, and any other shape
/// where it draws shapes.
#[test]
fn a_shape_the_pointer_cannot_take_is_refused() {
    let none = PointerCapabilities::default();
    let hides = PointerCapabilities {
        visibility: true,
        ..none
    };
    let draws = PointerCapabilities { icons: true, ..none };
    for &icon in CursorIcon::ALL {
        let operation = PointerOperation::for_icon(icon);
        let accepted = |capabilities| check_set_cursor_icon(capabilities, icon);
        let refused = Err(UnsupportedPointerOperation(operation));
        match icon {
            CursorIcon::Default => {
                assert_eq!(accepted(none), Ok(CheckedCursorIcon(icon)));
            }
            CursorIcon::Hidden => {
                assert_eq!(accepted(none), refused, "{icon:?}");
                assert_eq!(accepted(draws), refused, "{icon:?}");
                assert_eq!(accepted(hides), Ok(CheckedCursorIcon(icon)));
            }
            _ => {
                assert_eq!(accepted(none), refused, "{icon:?}");
                assert_eq!(accepted(hides), refused, "{icon:?}");
                assert_eq!(accepted(draws), Ok(CheckedCursorIcon(icon)), "{icon:?}");
            }
        }
    }
}
