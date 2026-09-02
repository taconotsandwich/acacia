//! Retained per-window pointer and keyboard facts for one frame.
//!
//! The window backend reports raw platform events through [`WindowEvents`]. This
//! module folds that queue into one snapshot per window: what the pointers are
//! and where they sit, which buttons and keys are held, the edges that happened
//! inside the frame, the wheel accumulated over the frame, and whether the
//! window lost focus. Everything that needs raw per-window input -- UI routing
//! and the gameplay input adapter alike -- reads these facts. Nothing keeps a
//! second copy.
//!
//! Positions are in physical window pixels, exactly as the platform reports
//! them; converting to logical coordinates needs the target window's scale and
//! belongs to the consumer that knows it.

use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::Resource;

use crate::clipboard::{WindowClipboardExchange, WindowClipboardRequestId, WindowClipboardResult};
use crate::text::{WindowComposition, WindowTextEvent, WindowTextInput};
use crate::{
    WindowCommand, WindowCommands, WindowEvent, WindowEventKind, WindowId, WindowMouseButton,
};

/// Identity of one pointer on a window.
///
/// A platform reports at most one mouse cursor per window; touch contacts and
/// pens carry their own identities and never collapse onto the mouse.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowPointerId(pub u64);

impl WindowPointerId {
    /// The system mouse cursor.
    pub const MOUSE: Self = Self(0);

    pub fn is_mouse(self) -> bool {
        self == Self::MOUSE
    }
}

/// Device kind behind a pointer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WindowPointerKind {
    /// An indirect device such as a mouse or trackpad.
    #[default]
    Mouse,
    /// A direct touch contact.
    Touch,
    /// A stylus or pen.
    Pen,
}

/// Which pointer buttons are held, as a mask over [`WindowMouseButton`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WindowMouseButtons(u8);

impl WindowMouseButtons {
    pub const EMPTY: Self = Self(0);

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, button: WindowMouseButton) -> bool {
        self.0 & button.bit() != 0
    }

    pub fn insert(&mut self, button: WindowMouseButton) {
        self.0 |= button.bit();
    }

    pub fn remove(&mut self, button: WindowMouseButton) {
        self.0 &= !button.bit();
    }

    pub fn clear(&mut self) {
        self.0 = 0;
    }

    /// Held buttons in declaration order.
    pub fn iter(self) -> impl Iterator<Item = WindowMouseButton> {
        const ALL: [WindowMouseButton; 4] = [
            WindowMouseButton::Left,
            WindowMouseButton::Right,
            WindowMouseButton::Middle,
            WindowMouseButton::Other,
        ];
        ALL.into_iter().filter(move |button| self.contains(*button))
    }
}

impl WindowMouseButton {
    fn bit(self) -> u8 {
        match self {
            Self::Left => 0b0001,
            Self::Right => 0b0010,
            Self::Middle => 0b0100,
            Self::Other => 0b1000,
        }
    }
}

/// One pointer-button edge reported inside the frame, in arrival order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowButtonTransition {
    pub button: WindowMouseButton,
    pub pressed: bool,
}

/// One key edge reported inside the frame, in arrival order.
///
/// `control_path` is the backend's device-qualified control name, such as
/// `Keyboard/Space`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowKeyTransition {
    pub control_path: String,
    pub pressed: bool,
}

/// Retained facts for one pointer on one window.
///
/// `position` and `buttons` survive across frames; `transitions`, `wheel`, and
/// `moved` describe only the current frame and are reset by
/// [`WindowInputFrame::begin_frame`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindowPointer {
    id: WindowPointerId,
    kind: WindowPointerKind,
    position: [f32; 2],
    buttons: WindowMouseButtons,
    transitions: Vec<WindowButtonTransition>,
    wheel: [f32; 2],
    moved: bool,
}

impl WindowPointer {
    fn new(id: WindowPointerId, kind: WindowPointerKind) -> Self {
        Self {
            id,
            kind,
            position: [0.0, 0.0],
            buttons: WindowMouseButtons::EMPTY,
            transitions: Vec::new(),
            wheel: [0.0, 0.0],
            moved: false,
        }
    }

    pub fn id(&self) -> WindowPointerId {
        self.id
    }

    pub fn kind(&self) -> WindowPointerKind {
        self.kind
    }

    /// Latest reported position in physical window pixels.
    pub fn position(&self) -> [f32; 2] {
        self.position
    }

    /// Whether the pointer reported a position inside this frame.
    pub fn moved(&self) -> bool {
        self.moved
    }

    pub fn buttons(&self) -> WindowMouseButtons {
        self.buttons
    }

    pub fn is_held(&self, button: WindowMouseButton) -> bool {
        self.buttons.contains(button)
    }

    /// Button edges reported inside this frame, in arrival order.
    pub fn transitions(&self) -> &[WindowButtonTransition] {
        &self.transitions
    }

    pub fn pressed_this_frame(&self, button: WindowMouseButton) -> bool {
        self.transitions
            .iter()
            .any(|edge| edge.button == button && edge.pressed)
    }

    pub fn released_this_frame(&self, button: WindowMouseButton) -> bool {
        self.transitions
            .iter()
            .any(|edge| edge.button == button && !edge.pressed)
    }

    /// Wheel movement accumulated over this frame.
    pub fn wheel(&self) -> [f32; 2] {
        self.wheel
    }

    fn begin_frame(&mut self) {
        self.transitions.clear();
        self.wheel = [0.0, 0.0];
        self.moved = false;
    }

    fn set_button(&mut self, button: WindowMouseButton, pressed: bool) {
        // A platform may repeat a press it already reported; only a real state
        // change is an edge.
        if self.buttons.contains(button) == pressed {
            return;
        }
        if pressed {
            self.buttons.insert(button);
        } else {
            self.buttons.remove(button);
        }
        self.transitions
            .push(WindowButtonTransition { button, pressed });
    }

    fn release_all(&mut self) {
        for button in self.buttons.iter() {
            self.transitions.push(WindowButtonTransition {
                button,
                pressed: false,
            });
        }
        self.buttons.clear();
    }
}

/// One window's retained input facts for the current frame.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowInputFrame {
    window: WindowId,
    focused: bool,
    focus_lost: bool,
    pointers: BTreeMap<WindowPointerId, WindowPointer>,
    keys_held: BTreeSet<String>,
    key_transitions: Vec<WindowKeyTransition>,
    text: WindowTextInput,
    clipboard: WindowClipboardExchange,
}

impl WindowInputFrame {
    pub fn new(window: WindowId) -> Self {
        Self {
            window,
            focused: true,
            focus_lost: false,
            pointers: BTreeMap::new(),
            keys_held: BTreeSet::new(),
            key_transitions: Vec::new(),
            text: WindowTextInput::default(),
            clipboard: WindowClipboardExchange::default(),
        }
    }

    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    /// Whether this window lost focus inside this frame. The pressed state it
    /// held was released in the same frame, so nothing stays stuck down while
    /// another window owns input.
    pub fn focus_lost(&self) -> bool {
        self.focus_lost
    }

    pub fn pointer(&self, id: WindowPointerId) -> Option<&WindowPointer> {
        self.pointers.get(&id)
    }

    pub fn pointers(&self) -> impl Iterator<Item = &WindowPointer> {
        self.pointers.values()
    }

    /// Mouse cursor position in physical window pixels, once the platform has
    /// reported one.
    pub fn cursor_position(&self) -> Option<[f32; 2]> {
        self.pointer(WindowPointerId::MOUSE)
            .map(WindowPointer::position)
    }

    /// Mouse buttons currently held.
    pub fn buttons(&self) -> WindowMouseButtons {
        self.pointer(WindowPointerId::MOUSE)
            .map_or(WindowMouseButtons::EMPTY, WindowPointer::buttons)
    }

    /// Wheel movement accumulated over this frame by the mouse cursor.
    pub fn wheel(&self) -> [f32; 2] {
        self.pointer(WindowPointerId::MOUSE)
            .map_or([0.0, 0.0], WindowPointer::wheel)
    }

    /// Key edges reported inside this frame, in arrival order.
    pub fn key_transitions(&self) -> &[WindowKeyTransition] {
        &self.key_transitions
    }

    pub fn is_key_held(&self, control_path: &str) -> bool {
        self.keys_held.contains(control_path)
    }

    pub fn keys_held(&self) -> impl Iterator<Item = &str> {
        self.keys_held.iter().map(String::as_str)
    }

    /// Text the platform committed to this window inside this frame.
    pub fn committed_text(&self) -> &str {
        self.text.committed()
    }

    /// Text events reported inside this frame, in arrival order.
    pub fn text_events(&self) -> &[WindowTextEvent] {
        self.text.events()
    }

    /// The uncommitted composition this window holds. It survives across
    /// frames until the platform commits or ends it, or focus leaves.
    pub fn composition(&self) -> &WindowComposition {
        self.text.composition()
    }

    /// Clipboard answers reported inside this frame, in arrival order.
    pub fn clipboard_results(&self) -> &[WindowClipboardResult] {
        self.clipboard.results()
    }

    /// Whether this window is still waiting for an answer to `request`.
    pub fn is_clipboard_pending(&self, request: WindowClipboardRequestId) -> bool {
        self.clipboard.is_pending(request)
    }

    /// Drop the previous frame's edges and accumulations, keeping held state.
    pub fn begin_frame(&mut self) {
        self.focus_lost = false;
        self.key_transitions.clear();
        for pointer in self.pointers.values_mut() {
            pointer.begin_frame();
        }
        self.text.begin_frame();
        self.clipboard.begin_frame();
    }

    /// Fold one backend event into this frame. Events that carry no input fact
    /// (resize, minimize, close) are ignored here; `Windows` owns them.
    pub fn ingest(&mut self, kind: &WindowEventKind) {
        match kind {
            WindowEventKind::Focused(true) => self.focused = true,
            WindowEventKind::Focused(false) => self.lose_focus(),
            WindowEventKind::KeyboardInput {
                control_path,
                pressed,
            } => self.set_key(control_path, *pressed),
            WindowEventKind::PointerMoved {
                pointer,
                kind,
                x,
                y,
            } => {
                let pointer = self.pointer_mut(*pointer, *kind);
                pointer.position = [*x, *y];
                pointer.moved = true;
            }
            WindowEventKind::PointerButton {
                pointer,
                kind,
                button,
                pressed,
            } => self
                .pointer_mut(*pointer, *kind)
                .set_button(*button, *pressed),
            WindowEventKind::PointerWheel {
                pointer,
                kind,
                delta_x,
                delta_y,
            } => {
                let pointer = self.pointer_mut(*pointer, *kind);
                pointer.wheel[0] += *delta_x;
                pointer.wheel[1] += *delta_y;
            }
            WindowEventKind::Text(event) => self.text.ingest(event),
            WindowEventKind::Clipboard(result) => self.clipboard.ingest(result),
            WindowEventKind::Resized { .. }
            | WindowEventKind::Minimized(_)
            | WindowEventKind::CloseRequested => {}
        }
    }

    /// Wait for the backend's answer to one clipboard exchange this window
    /// asked for.
    pub(crate) fn expect_clipboard(&mut self, request: WindowClipboardRequestId) {
        self.clipboard.expect(request);
    }

    fn pointer_mut(&mut self, id: WindowPointerId, kind: WindowPointerKind) -> &mut WindowPointer {
        self.pointers
            .entry(id)
            .or_insert_with(|| WindowPointer::new(id, kind))
    }

    fn set_key(&mut self, control_path: &str, pressed: bool) {
        // Platform auto-repeat re-reports a held key, and a release can arrive
        // for a key this window never saw pressed; neither is an edge.
        if pressed {
            if !self.keys_held.insert(control_path.to_owned()) {
                return;
            }
        } else if !self.keys_held.remove(control_path) {
            return;
        }
        self.key_transitions.push(WindowKeyTransition {
            control_path: control_path.to_owned(),
            pressed,
        });
    }

    fn lose_focus(&mut self) {
        self.focused = false;
        self.focus_lost = true;
        for control_path in std::mem::take(&mut self.keys_held) {
            self.key_transitions.push(WindowKeyTransition {
                control_path,
                pressed: false,
            });
        }
        for pointer in self.pointers.values_mut() {
            pointer.release_all();
        }
        self.text.lose_focus();
        self.clipboard.lose_focus();
    }
}

/// Whether an event reports a pointer, keyboard, text, clipboard, or focus
/// fact. Resize, minimize, and close belong to `Windows`, not to an input
/// frame.
fn carries_input_fact(kind: &WindowEventKind) -> bool {
    match kind {
        WindowEventKind::Focused(_)
        | WindowEventKind::KeyboardInput { .. }
        | WindowEventKind::PointerButton { .. }
        | WindowEventKind::PointerMoved { .. }
        | WindowEventKind::PointerWheel { .. }
        | WindowEventKind::Text(_)
        | WindowEventKind::Clipboard(_) => true,
        WindowEventKind::Resized { .. }
        | WindowEventKind::Minimized(_)
        | WindowEventKind::CloseRequested => false,
    }
}

/// The retained input frame of every window the backend has reported input for.
#[derive(Debug, Default, Clone)]
pub struct WindowInputFrames {
    frames: BTreeMap<WindowId, WindowInputFrame>,
    next_clipboard_request: u64,
}

impl Resource for WindowInputFrames {}

impl WindowInputFrames {
    /// Start a new frame for every window: edges and accumulations reset, held
    /// state survives.
    pub fn begin_frame(&mut self) {
        for frame in self.frames.values_mut() {
            frame.begin_frame();
        }
    }

    /// Fold one backend event into its own window's frame. No other window sees
    /// it. Events that carry no input fact never materialize a frame, so a
    /// window that only resized or closed keeps none.
    pub fn ingest(&mut self, event: &WindowEvent) {
        if !carries_input_fact(&event.kind) {
            return;
        }
        // A clipboard answer only means something to the window that asked, and
        // asking already built that window's frame. It never materializes one.
        if matches!(event.kind, WindowEventKind::Clipboard(_)) {
            if let Some(frame) = self.frames.get_mut(&event.id) {
                frame.ingest(&event.kind);
            }
            return;
        }
        self.frames
            .entry(event.id)
            .or_insert_with(|| WindowInputFrame::new(event.id))
            .ingest(&event.kind);
    }

    /// Ask `window`'s backend to read its clipboard as text.
    ///
    /// The request is queued for the backend and stays pending on that window's
    /// frame until the backend answers it through
    /// [`WindowInputFrame::clipboard_results`]. Focus loss abandons it.
    pub fn read_clipboard_text(
        &mut self,
        window: WindowId,
        commands: &mut WindowCommands,
    ) -> WindowClipboardRequestId {
        let request = self.begin_clipboard_request(window);
        commands.queue.push(WindowCommand::ReadClipboardText {
            id: window,
            request,
        });
        request
    }

    /// Ask `window`'s backend to put `text` on its clipboard. The write is
    /// answered like a read, so a platform that refuses it is never silent.
    pub fn write_clipboard_text(
        &mut self,
        window: WindowId,
        commands: &mut WindowCommands,
        text: impl Into<String>,
    ) -> WindowClipboardRequestId {
        let request = self.begin_clipboard_request(window);
        commands.queue.push(WindowCommand::WriteClipboardText {
            id: window,
            request,
            text: text.into(),
        });
        request
    }

    /// Allocate the next request id and record it as pending on `window`. Ids
    /// are unique across windows, so an answer can never be taken by a window
    /// that did not ask for it.
    fn begin_clipboard_request(&mut self, window: WindowId) -> WindowClipboardRequestId {
        self.next_clipboard_request = self.next_clipboard_request.wrapping_add(1);
        let request = WindowClipboardRequestId(self.next_clipboard_request);
        self.frames
            .entry(window)
            .or_insert_with(|| WindowInputFrame::new(window))
            .expect_clipboard(request);
        request
    }

    pub fn get(&self, window: WindowId) -> Option<&WindowInputFrame> {
        self.frames.get(&window)
    }

    pub fn iter(&self) -> impl Iterator<Item = (WindowId, &WindowInputFrame)> {
        self.frames.iter().map(|(id, frame)| (*id, frame))
    }

    pub fn remove(&mut self, window: WindowId) -> Option<WindowInputFrame> {
        self.frames.remove(&window)
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

#[cfg(test)]
#[path = "tests/input/mod.rs"]
mod tests;
