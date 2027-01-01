use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureKind, TextureRef};
use acacia_input_core::cursor::{CursorMode, CursorState, WindowCursorImage};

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

#[test]
fn check_set_cursor_refuses_non_finite_hotspot_software_mode_render_kinds_and_unsupported_pointer() {
    let caps = every_pointer_capability();
    let asset = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(1 << 32));
    let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(1 << 32));
    let render_asset = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));

    for bad_hotspot in [
        [f32::NAN, 0.0],
        [0.0, f32::NAN],
        [f32::INFINITY, 0.0],
        [0.0, f32::NEG_INFINITY],
    ] {
        assert_eq!(
            check_set_cursor(caps, true, asset, bad_hotspot, CursorMode::Auto),
            Err(CursorError::NonFiniteHotspot),
            "{bad_hotspot:?}"
        );
    }

    assert_eq!(
        check_set_cursor(caps, true, TextureRef::nil(), [0.0, 0.0], CursorMode::ForceSoftware),
        Err(CursorError::SoftwareCursorUnsupported)
    );
    assert_eq!(
        check_set_cursor(caps, true, asset, [0.0, 0.0], CursorMode::ForceSoftware),
        Err(CursorError::SoftwareCursorUnsupported)
    );

    assert_eq!(
        check_set_cursor(caps, true, render, [0.0, 0.0], CursorMode::Auto),
        Err(CursorError::NoCpuPixels(TextureKind::RuntimeRenderTexture))
    );
    assert_eq!(
        check_set_cursor(caps, true, render_asset, [0.0, 0.0], CursorMode::Auto),
        Err(CursorError::NoCpuPixels(TextureKind::RenderTexture))
    );

    let no_images = PointerCapabilities::default();
    assert_eq!(
        check_set_cursor(no_images, true, asset, [0.0, 0.0], CursorMode::Auto),
        Err(CursorError::CustomImagesUnsupported)
    );
    assert_eq!(
        check_set_cursor(no_images, true, runtime, [0.0, 0.0], CursorMode::Auto),
        Err(CursorError::CustomImagesUnsupported)
    );
    assert!(
        check_set_cursor(no_images, true, TextureRef::nil(), [0.0, 0.0], CursorMode::Auto).is_ok(),
        "clearing back to the OS cursor needs no custom image capability"
    );

    assert_eq!(
        check_set_cursor(caps, false, asset, [0.0, 0.0], CursorMode::Auto),
        Err(CursorError::RenderingUnavailable)
    );
    assert_eq!(
        check_set_cursor(caps, false, runtime, [0.0, 0.0], CursorMode::Auto),
        Err(CursorError::RenderingUnavailable)
    );
    assert!(
        check_set_cursor(caps, false, TextureRef::nil(), [0.0, 0.0], CursorMode::Auto).is_ok(),
        "clearing back to the OS cursor needs no rendering package"
    );

    assert!(check_set_cursor(caps, true, asset, [4.0, 8.0], CursorMode::Auto).is_ok());
    assert!(check_set_cursor(caps, true, runtime, [0.0, 0.0], CursorMode::Auto).is_ok());
}

#[test]
fn apply_set_cursor_nil_clears_at_once_and_last_call_wins_with_shape() {
    let caps = every_pointer_capability();
    let asset = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
    let mut input = Input::new();
    let mut cursor = CursorState::new();

    // Order 1: unresolved picture first, then shape -> shape withdraws pending picture.
    let picture_req = check_set_cursor(caps, true, asset, [3.0, 5.0], CursorMode::Auto).unwrap();
    apply_set_cursor(&mut cursor, WINDOW, picture_req);
    assert_eq!(cursor.texture, asset);
    assert!(cursor.is_picture_pending());

    let shape_req = check_set_cursor_icon(caps, CursorIcon::Crosshair).unwrap();
    apply_set_cursor_icon(&mut input, WINDOW, shape_req);
    withdraw_cursor_picture(&mut cursor, WINDOW);
    assert!(!cursor.is_picture_pending());
    assert_eq!(cursor.texture, TextureRef::nil());
    assert_eq!(
        resolved(&mut input, &mut cursor),
        vec![(WINDOW, CursorIcon::Crosshair, None)]
    );

    // Order 2: shape first, then picture -> picture stays pending for the host resolver,
    // while nil clears the shape at once.
    let picture_req = check_set_cursor(caps, true, asset, [1.0, 2.0], CursorMode::Auto).unwrap();
    apply_set_cursor(&mut cursor, WINDOW, picture_req);
    assert!(cursor.is_picture_pending());
    assert_eq!(cursor.texture, asset);

    let clear_req = check_set_cursor(caps, true, TextureRef::nil(), [0.0, 0.0], CursorMode::Auto).unwrap();
    apply_set_cursor(&mut cursor, WINDOW, clear_req);
    clear_cursor_request(&mut input, WINDOW);
    assert!(!cursor.is_picture_pending());
    assert_eq!(cursor.texture, TextureRef::nil());
    assert_eq!(InputState::of(&input).script_cursor_request(WINDOW), None);
    assert_eq!(
        cursor.window_appearance(WINDOW).map(|state| (state.icon, state.dirty)),
        Some((CursorIcon::Default, true))
    );
}
