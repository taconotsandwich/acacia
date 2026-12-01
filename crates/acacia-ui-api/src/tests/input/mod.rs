//! Tests for pointer and cursor ABI mirrors and conversions.

use crate::UiCursorIcon;

#[test]
fn cursor_icon_discriminants_cover_every_variant() {
    for (index, icon) in UiCursorIcon::ALL.iter().copied().enumerate() {
        assert_eq!(icon.to_u32(), index as u32);
        assert_eq!(UiCursorIcon::from_u32(icon.to_u32()), Some(icon));
    }
}

#[cfg(feature = "window")]
#[test]
fn window_vocabulary_round_trips_through_ui_abi() {
    use crate::{UiPointerButton, UiPointerButtons, UiPointerType};
    use acacia_window::{CursorIcon, PointerButton, PointerButtons, PointerKind};

    for kind in [PointerKind::Mouse, PointerKind::Touch, PointerKind::Pen] {
        let abi = UiPointerType::from(kind);
        assert_eq!(PointerKind::from(abi), kind);
    }

    for (window, abi) in [
        (PointerButton::Left, UiPointerButton::Primary),
        (PointerButton::Right, UiPointerButton::Secondary),
        (PointerButton::Middle, UiPointerButton::Auxiliary),
        (PointerButton::Back, UiPointerButton::Back),
        (PointerButton::Forward, UiPointerButton::Forward),
    ] {
        assert_eq!(UiPointerButton::from(window), abi);
        assert_eq!(PointerButton::try_from(abi), Ok(window));

        let mut window_mask = PointerButtons::EMPTY;
        window_mask.insert(window);
        let abi_mask = UiPointerButtons::from(window_mask);
        assert_ne!(abi_mask, UiPointerButtons::EMPTY);
        assert_eq!(PointerButtons::from(abi_mask), window_mask);
    }

    assert_eq!(UiPointerButton::from(PointerButton::Other), UiPointerButton::None);
    assert_eq!(PointerButton::try_from(UiPointerButton::None), Err(()));

    let mut other_mask = PointerButtons::EMPTY;
    other_mask.insert(PointerButton::Other);
    assert_eq!(UiPointerButtons::from(other_mask), UiPointerButtons::EMPTY);

    for abi in UiCursorIcon::ALL.iter().copied() {
        let window = CursorIcon::from(abi);
        assert_eq!(UiCursorIcon::from(window), abi);
    }
}
