//! Key labels from the Linux display server's xkb keymap.

use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

use super::super::input::SharedInputQueue;

mod x11;
mod xkb;

/// The display server's labels, kept installed in the input queue.
pub(in crate::event_loop) enum LinuxKeyLabels {
    X11(x11::X11KeyLabels),
}

impl LinuxKeyLabels {
    /// Installs the labels of the display `event_loop` connects to in
    /// `queue`, and keeps what reads them again. None for a display that
    /// gives no keymap.
    pub(in crate::event_loop) fn watch(
        event_loop: &impl HasDisplayHandle,
        queue: &SharedInputQueue,
    ) -> Option<Self> {
        let labels = match event_loop.display_handle().ok()?.as_raw() {
            RawDisplayHandle::Xlib(display) => {
                let display = display.display?;
                // SAFETY: the display is the event loop's, and the handler
                // reads only while the event loop runs.
                Self::X11(unsafe { x11::X11KeyLabels::new(display) }?)
            }
            _ => return None,
        };
        labels.window_focused(queue);
        Some(labels)
    }

    /// A window gained focus. The layout may have changed while no window
    /// had it, and X11 tells only winit, so the keymap is read again.
    pub(in crate::event_loop) fn window_focused(&self, queue: &SharedInputQueue) {
        match self {
            Self::X11(labels) => labels.install(queue),
        }
    }
}
