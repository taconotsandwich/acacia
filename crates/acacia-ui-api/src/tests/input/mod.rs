//! Tests for pointer and cursor ABI mirrors and conversions.

use crate::UiCursorIcon;

#[test]
fn cursor_icon_discriminants_cover_every_variant() {
    for (index, icon) in UiCursorIcon::ALL.iter().copied().enumerate() {
        assert_eq!(icon.to_u32(), index as u32);
        assert_eq!(UiCursorIcon::from_u32(icon.to_u32()), Some(icon));
    }
}
