//! Key labels from the Wayland compositor. winit keeps its keyboard to
//! itself, so this binds its own `wl_keyboard` on winit's display, in its
//! own event queue, and compiles each keymap the compositor sends.

use std::ffi::c_void;
use std::fs::File;
use std::mem::ManuallyDrop;
use std::os::unix::fs::FileExt;
use std::ptr::NonNull;

use acacia_input_core::key_labels::KeyLabels;
use wayland_backend::client::Backend;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::{self, KeymapFormat, WlKeyboard};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use xkbcommon_dl::{xkb_keymap_compile_flags, xkb_keymap_format};

use super::super::super::input::SharedInputQueue;
use super::xkb::{Context, Keymap};

/// Reads the first seat's keyboard over winit's own display.
pub(in crate::event_loop) struct WaylandKeyLabels {
    /// Dropped only by [`Self::close`], while winit's display is live: its
    /// drop destroys the queue on the display, so after the display closes
    /// it leaks instead.
    queue: ManuallyDrop<EventQueue<Keyboard>>,
    keyboard: Keyboard,
}

impl WaylandKeyLabels {
    /// None when libxkbcommon is missing or the compositor has no seat.
    ///
    /// # Safety
    ///
    /// `display` is a live `wl_display` that stays live until
    /// [`Self::close`].
    pub(super) unsafe fn new(display: NonNull<c_void>) -> Option<Self> {
        let context = Context::new()?;
        // SAFETY: the caller keeps the display live; the backend uses it as
        // a guest, beside winit's own.
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<Keyboard>(&connection).ok()?;
        globals
            .bind::<WlSeat, _, _>(&queue.handle(), 1..=7, ())
            .ok()?;
        let mut keyboard = Keyboard::new(context);
        // The seat answers with its capabilities, and the keyboard asked for
        // then with its keymap.
        for _ in 0..2 {
            queue.roundtrip(&mut keyboard).ok()?;
        }
        Some(Self {
            queue: ManuallyDrop::new(queue),
            keyboard,
        })
    }

    /// Handles what winit read into this queue, and installs the labels in
    /// `queue` when the keymap or its layout changed.
    pub(super) fn dispatch(&mut self, queue: &SharedInputQueue) {
        if self.queue.dispatch_pending(&mut self.keyboard).is_err() {
            return;
        }
        // A keyboard asked for while dispatching goes out now.
        let _ = self.queue.flush();
        if let Some(labels) = self.keyboard.take_labels() {
            queue
                .lock()
                .expect("input queue lock poisoned")
                .install_key_labels(labels);
        }
    }

    /// Destroys the queue, while winit's display is live.
    pub(super) fn close(self) {
        drop(ManuallyDrop::into_inner(self.queue));
    }
}

/// The keyboard the compositor describes: its keymap and the layout in
/// effect. The queue dispatches into it.
pub(super) struct Keyboard {
    context: Context,
    keyboard: Option<WlKeyboard>,
    keymap: Option<Keymap>,
    layout: u32,
    changed: bool,
}

impl Keyboard {
    fn new(context: Context) -> Self {
        Self {
            context,
            keyboard: None,
            keymap: None,
            layout: 0,
            changed: false,
        }
    }

    /// Compiles `text`, a keymap in the xkb text format. A keymap that does
    /// not compile gives no labels, so the installed ones stay.
    fn keymap_text(&mut self, text: &[u8]) {
        // The compositor's keymap ends in a NUL.
        let end = text
            .iter()
            .rposition(|&byte| byte != 0)
            .map_or(0, |last| last + 1);
        let text = &text[..end];
        let xkb = self.context.xkb;
        // SAFETY: the context is live and the text is a live slice of the
        // given length; the keymap is a new reference or null.
        self.keymap = unsafe {
            Keymap::from_raw(
                xkb,
                (xkb.xkb_keymap_new_from_buffer)(
                    self.context.raw,
                    text.as_ptr().cast(),
                    text.len(),
                    xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                    xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
                ),
            )
        };
        self.changed = true;
    }

    /// The layout in effect is now `layout`, an xkb group.
    fn set_layout(&mut self, layout: u32) {
        if layout != self.layout {
            self.layout = layout;
            self.changed = true;
        }
    }

    /// The labels, when the keymap or its layout changed since the last
    /// call.
    fn take_labels(&mut self) -> Option<KeyLabels> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        self.keymap.as_ref()?.labels(self.layout)
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Keyboard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Keyboard {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        if capabilities.contains(Capability::Keyboard) {
            if state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(queue, ()));
            }
        } else {
            match state.keyboard.take() {
                Some(keyboard) => {
                    if keyboard.version() >= 3 {
                        keyboard.release();
                    }
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Keyboard {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                let mut text = vec![0; size as usize];
                if File::from(fd).read_exact_at(&mut text, 0).is_ok() {
                    state.keymap_text(&text);
                }
            }
            wl_keyboard::Event::Modifiers { group, .. } => state.set_layout(group),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/event_loop/key_labels/linux/wayland.rs"]
mod tests;
