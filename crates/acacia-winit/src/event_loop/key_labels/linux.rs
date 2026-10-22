//! Key labels from the Linux display server's xkb keymap.

use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

use super::super::input::SharedInputQueue;

#[cfg(feature = "wayland")]
mod wayland;
#[cfg(feature = "x11")]
mod x11;
mod xkb;

/// The display server's labels, kept installed in the input queue.
pub(in crate::event_loop) enum LinuxKeyLabels {
    #[cfg(feature = "x11")]
    X11(x11::X11KeyLabels),
    #[cfg(feature = "wayland")]
    Wayland(wayland::WaylandKeyLabels),
}

impl LinuxKeyLabels {
    /// Installs the labels of the display `event_loop` connects to in
    /// `queue`, and keeps what reads them again. None for a display that
    /// gives no keymap.
    pub(in crate::event_loop) fn watch(
        event_loop: &impl HasDisplayHandle,
        queue: &SharedInputQueue,
    ) -> Option<Self> {
        match event_loop.display_handle().ok()?.as_raw() {
            #[cfg(feature = "x11")]
            RawDisplayHandle::Xlib(display) => {
                let display = display.display?;
                // SAFETY: the display is the event loop's, and the handler
                // reads only while the event loop runs.
                let labels = unsafe { x11::X11KeyLabels::new(display) }?;
                labels.install(queue);
                Some(Self::X11(labels))
            }
            #[cfg(feature = "wayland")]
            RawDisplayHandle::Wayland(display) => {
                // SAFETY: the display is the event loop's, and the handler
                // closes the labels when the event loop exits, before the
                // display closes.
                let mut labels = unsafe { wayland::WaylandKeyLabels::new(display.display) }?;
                labels.dispatch(queue);
                Some(Self::Wayland(labels))
            }
            _ => None,
        }
    }

    /// A window gained focus. The layout may have changed while no window
    /// had it, and X11 tells only winit, so the keymap is read again.
    #[cfg(feature = "x11")]
    pub(in crate::event_loop) fn window_focused(&self, queue: &SharedInputQueue) {
        match self {
            Self::X11(labels) => labels.install(queue),
            #[cfg(feature = "wayland")]
            Self::Wayland(_) => {}
        }
    }

    /// The event loop handled its events. A Wayland compositor sends a new
    /// keymap or layout as events, which winit reads in with its own.
    #[cfg(feature = "wayland")]
    pub(in crate::event_loop) fn about_to_wait(&mut self, queue: &SharedInputQueue) {
        match self {
            #[cfg(feature = "x11")]
            Self::X11(_) => {}
            Self::Wayland(labels) => labels.dispatch(queue),
        }
    }

    /// Releases what reads the labels. Called while the display is live.
    #[cfg(feature = "wayland")]
    pub(in crate::event_loop) fn close(self) {
        match self {
            #[cfg(feature = "x11")]
            Self::X11(_) => {}
            Self::Wayland(labels) => labels.close(),
        }
    }
}
