//! An xkb keymap labels each key as its layout prints it.

use std::ffi::CStr;
use std::ptr::null;

use xkbcommon_dl::{xkb_keymap_compile_flags, xkb_rule_names};

use super::*;

/// The keymap xkb compiles for `layout` from its rule names, as a server
/// with no keymap file would.
pub(in super::super) fn keymap(context: &Context, layout: &CStr) -> Keymap {
    let names = xkb_rule_names {
        rules: null(),
        model: null(),
        layout: layout.as_ptr(),
        variant: null(),
        options: null(),
    };
    // SAFETY: the names are live C strings or null; the keymap is a new
    // reference or null.
    unsafe {
        Keymap::from_raw(
            context.xkb,
            (context.xkb.xkb_keymap_new_from_names)(
                context.raw,
                &names,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            ),
        )
    }
    .expect("xkb compiles the layout")
}

#[test]
fn xkb_fr_keymap_labels_key_w_as_z() {
    let context = Context::new().expect("libxkbcommon is installed");
    let labels = keymap(&context, c"fr").labels(0).expect("xkb makes a state");
    assert_eq!(labels.label("KeyW"), Some("Z"));
    assert_eq!(labels.label("KeyQ"), Some("A"));
    assert_eq!(labels.label("Semicolon"), Some("M"));
    assert_eq!(labels.label("Digit1"), Some("&"));
    assert_eq!(labels.label("BracketLeft"), Some("^"), "a dead key shows its mark");
}

#[test]
fn xkb_labels_read_the_layout_in_effect() {
    let context = Context::new().expect("libxkbcommon is installed");
    let keymap = keymap(&context, c"us,fr");
    let us = keymap.labels(0).expect("xkb makes a state");
    let fr = keymap.labels(1).expect("xkb makes a state");
    assert_eq!(us.label("KeyW"), Some("W"));
    assert_eq!(fr.label("KeyW"), Some("Z"));
}

#[test]
fn xkb_dead_key_marks_map_keycap_characters() {
    let context = Context::new().expect("libxkbcommon is installed");
    for (symbol, expected) in [
        (keysyms::dead_grave, '`'),
        (keysyms::dead_acute, '´'),
        (keysyms::dead_circumflex, '^'),
        (keysyms::dead_tilde, '~'),
        (keysyms::dead_macron, '¯'),
        (keysyms::dead_breve, '˘'),
        (keysyms::dead_abovedot, '˙'),
        (keysyms::dead_diaeresis, '¨'),
        (keysyms::dead_abovering, '˚'),
        (keysyms::dead_doubleacute, '˝'),
        (keysyms::dead_caron, 'ˇ'),
        (keysyms::dead_cedilla, '¸'),
        (keysyms::dead_ogonek, '˛'),
    ] {
        assert_eq!(
            symbol_text(context.xkb, symbol).as_deref(),
            Some(expected.encode_utf8(&mut [0u8; 4]) as &str)
        );
    }
    assert_eq!(dead_key_mark(keysyms::a), None);
}
