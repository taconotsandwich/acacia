//! Key labels from an xkb keymap, the form X11 and Wayland both give the
//! keyboard layout in.

use std::ffi::CStr;

use acacia_input_core::key_labels::KeyLabels;
use winit::platform::scancode::PhysicalKeyExtScancode;
use xkbcommon_dl::{
    XkbCommon, keysyms, xkb_context, xkb_context_flags, xkb_keymap, xkb_keysym_t, xkb_state,
    xkbcommon_option,
};

use super::super::labels_from;

/// xkb numbers each key by its evdev code plus 8.
const EVDEV_OFFSET: u32 = 8;

/// An xkb context, which compiles keymaps. Released when dropped.
pub(super) struct Context {
    pub(super) xkb: &'static XkbCommon,
    pub(super) raw: *mut xkb_context,
}

impl Context {
    /// None when libxkbcommon is not installed.
    pub(super) fn new() -> Option<Self> {
        let xkb = xkbcommon_option()?;
        // SAFETY: returns a new reference or null. A keymap comes from the
        // display server, so the environment's default names are not read.
        let raw =
            unsafe { (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_ENVIRONMENT_NAMES) };
        (!raw.is_null()).then_some(Self { xkb, raw })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the value owns one reference.
        unsafe { (self.xkb.xkb_context_unref)(self.raw) };
    }
}

/// A compiled keymap. Released when dropped.
pub(super) struct Keymap {
    xkb: &'static XkbCommon,
    pub(super) raw: *mut xkb_keymap,
}

impl Keymap {
    /// # Safety
    ///
    /// `raw` is null or a keymap reference the value takes over.
    pub(super) unsafe fn from_raw(xkb: &'static XkbCommon, raw: *mut xkb_keymap) -> Option<Self> {
        (!raw.is_null()).then_some(Self { xkb, raw })
    }

    /// The labels of the keymap's layout `layout` (an xkb group), with no
    /// modifier held.
    pub(super) fn labels(&self, layout: u32) -> Option<KeyLabels> {
        // SAFETY: the keymap is live; the state is a new reference or null.
        let state = unsafe { State::from_raw(self.xkb, (self.xkb.xkb_state_new)(self.raw)) }?;
        // SAFETY: the state is live. No modifier is held, and the layout is
        // locked.
        unsafe { (self.xkb.xkb_state_update_mask)(state.raw, 0, 0, 0, 0, 0, layout) };
        Some(labels_from(|code| {
            let key = code.to_scancode()?.checked_add(EVDEV_OFFSET)?;
            // SAFETY: the state is live; a key the keymap lacks gives no
            // symbol.
            let symbol = unsafe { (self.xkb.xkb_state_key_get_one_sym)(state.raw, key) };
            symbol_text(self.xkb, symbol)
        }))
    }
}

impl Drop for Keymap {
    fn drop(&mut self) {
        // SAFETY: the value owns one reference.
        unsafe { (self.xkb.xkb_keymap_unref)(self.raw) };
    }
}

/// A keyboard state. Released when dropped.
pub(super) struct State {
    xkb: &'static XkbCommon,
    raw: *mut xkb_state,
}

impl State {
    /// # Safety
    ///
    /// `raw` is null or a state reference the value takes over.
    pub(super) unsafe fn from_raw(xkb: &'static XkbCommon, raw: *mut xkb_state) -> Option<Self> {
        (!raw.is_null()).then_some(Self { xkb, raw })
    }

    /// The layout in effect.
    #[cfg(feature = "x11")]
    pub(super) fn layout(&self) -> u32 {
        use xkbcommon_dl::xkb_state_component;

        // SAFETY: the state is live.
        unsafe {
            (self.xkb.xkb_state_serialize_layout)(
                self.raw,
                xkb_state_component::XKB_STATE_LAYOUT_EFFECTIVE,
            )
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // SAFETY: the value owns one reference.
        unsafe { (self.xkb.xkb_state_unref)(self.raw) };
    }
}

/// The text a key with `symbol` shows. A dead key types nothing by itself,
/// so it shows its mark, as its keycap does.
fn symbol_text(xkb: &XkbCommon, symbol: xkb_keysym_t) -> Option<String> {
    if let Some(mark) = dead_key_mark(symbol) {
        return Some(mark.into());
    }
    let mut text = [0u8; 8];
    // SAFETY: the buffer is a local of the given length.
    let written = unsafe { (xkb.xkb_keysym_to_utf8)(symbol, text.as_mut_ptr().cast(), text.len()) };
    if written <= 0 {
        return None;
    }
    CStr::from_bytes_until_nul(&text)
        .ok()?
        .to_str()
        .ok()
        .map(str::to_owned)
}

fn dead_key_mark(symbol: xkb_keysym_t) -> Option<char> {
    Some(match symbol {
        keysyms::dead_grave => '`',
        keysyms::dead_acute => '´',
        keysyms::dead_circumflex => '^',
        keysyms::dead_tilde => '~',
        keysyms::dead_macron => '¯',
        keysyms::dead_breve => '˘',
        keysyms::dead_abovedot => '˙',
        keysyms::dead_diaeresis => '¨',
        keysyms::dead_abovering => '˚',
        keysyms::dead_doubleacute => '˝',
        keysyms::dead_caron => 'ˇ',
        keysyms::dead_cedilla => '¸',
        keysyms::dead_ogonek => '˛',
        _ => return None,
    })
}

#[cfg(test)]
#[path = "../../../tests/event_loop/key_labels/linux/xkb.rs"]
pub(super) mod tests;
