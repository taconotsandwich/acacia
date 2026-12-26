//! Key labels from the X server: the core keyboard's keymap, in the layout
//! it has in effect.

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};

use acacia_input_core::key_labels::KeyLabels;
use x11_dl::xlib_xcb::Xlib_xcb;
use xkbcommon_dl::x11::{
    XKB_X11_MIN_MAJOR_XKB_VERSION, XKB_X11_MIN_MINOR_XKB_VERSION, XkbCommonX11, xkb_x11_setup_xkb_extension_flags,
    xkbcommon_x11_option,
};
use xkbcommon_dl::xkb_keymap_compile_flags;

use super::super::super::input::SharedInputQueue;
use super::xkb::{Context, Keymap, State};

/// Reads the core keyboard's keymap over winit's own connection.
pub(in crate::event_loop) struct X11KeyLabels {
    x11: &'static XkbCommonX11,
    context: Context,
    connection: NonNull<c_void>,
    keyboard: i32,
}

impl X11KeyLabels {
    /// None when libxkbcommon-x11 or the server's XKB is missing.
    ///
    /// # Safety
    ///
    /// `display` is a live Xlib display that outlives every read.
    pub(super) unsafe fn new(display: NonNull<c_void>) -> Option<Self> {
        let x11 = xkbcommon_x11_option()?;
        let xlib_xcb = Xlib_xcb::open().ok()?;
        // SAFETY: the caller keeps the display live; its XCB connection
        // lives as long.
        let connection = NonNull::new(unsafe { (xlib_xcb.XGetXCBConnection)(display.as_ptr().cast()) })?;
        // SAFETY: the connection is live; the version and event outputs may
        // be null.
        let ready = unsafe {
            (x11.xkb_x11_setup_xkb_extension)(
                connection.as_ptr(),
                XKB_X11_MIN_MAJOR_XKB_VERSION,
                XKB_X11_MIN_MINOR_XKB_VERSION,
                xkb_x11_setup_xkb_extension_flags::XKB_X11_SETUP_XKB_EXTENSION_NO_FLAGS,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if ready != 1 {
            return None;
        }
        // SAFETY: the connection is live and has XKB set up.
        let keyboard = unsafe { (x11.xkb_x11_get_core_keyboard_device_id)(connection.as_ptr()) };
        if keyboard < 0 {
            return None;
        }
        Some(Self {
            x11,
            context: Context::new()?,
            connection,
            keyboard,
        })
    }

    /// Installs the server's current labels in `queue`.
    pub(super) fn install(&self, queue: &SharedInputQueue) {
        install_key_labels(queue, self.read());
    }

    fn read(&self) -> Option<KeyLabels> {
        let connection = self.connection.as_ptr();
        let xkb = self.context.xkb;
        // SAFETY: the context and connection are live; the keymap is a new
        // reference or null.
        let keymap = unsafe {
            Keymap::from_raw(
                xkb,
                (self.x11.xkb_x11_keymap_new_from_device)(
                    self.context.raw,
                    connection,
                    self.keyboard,
                    xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
                ),
            )
        }?;
        // SAFETY: the keymap and connection are live; the state is a new
        // reference or null.
        let state = unsafe {
            State::from_raw(
                xkb,
                (self.x11.xkb_x11_state_new_from_device)(keymap.raw, connection, self.keyboard),
            )
        }?;
        keymap.labels(state.layout())
    }
}

/// Installs `labels` in `queue` when present, leaving any installed labels
/// unchanged on `None`.
fn install_key_labels(queue: &SharedInputQueue, labels: Option<KeyLabels>) {
    if let Some(labels) = labels {
        queue
            .lock()
            .expect("input queue lock poisoned")
            .install_key_labels(labels);
    }
}

#[cfg(test)]
#[path = "../../../tests/event_loop/key_labels/linux/x11.rs"]
mod tests;
