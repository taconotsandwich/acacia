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

use acacia_core::{Task, WindowId};
use acacia_ecs::Resource;
use acacia_input_core::PointerId;

use crate::clipboard::task::WindowClipboardPromise;
use crate::clipboard::{
    WindowClipboardExchange, WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult,
};
use crate::text::{WindowComposition, WindowTextEvent, WindowTextInput};
use crate::{PointerButton, WindowCommand, WindowCommands, WindowError, WindowEvent, WindowEventKind};

mod pointer;

pub use pointer::{
    PointerButtons, PointerKind, WindowButtonTransition, WindowDoubleClickConfig, WindowPointer, WindowPointerRay,
    WindowPointerSample, WindowWheel, WindowWheelPhase, WindowWheelUnit,
};

/// One key edge reported inside the frame, in arrival order.
///
/// `control_path` is the backend's device-qualified control name, such as
/// `Keyboard/Space`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowKeyTransition {
    pub control_path: String,
    pub pressed: bool,
    /// Modifiers when this edge occurred, including chords released before
    /// the next frame is processed.
    pub modifiers: WindowKeyModifiers,
    /// Pointer sequence index at the moment this edge occurred.
    pub pointer_sequence: usize,
    /// Order among keyboard events in this frame.
    pub key_sequence: usize,
    /// Count of the frame's text events before this transition.
    pub text_before: usize,
    /// Whether this release was synthesized by focus loss (cancel rather than key-up).
    pub focus_lost_cancel: bool,
}

/// One key going down inside the frame, in arrival order, and where it came
/// among the frame's text. Each auto-repeat of a held key is one more press,
/// though not one more edge.
///
/// Consumers that act once per press read these; consumers that track what
/// is held read [`WindowKeyTransition`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowKeyPress {
    pub control_path: String,
    /// Modifiers held when the key went down.
    pub modifiers: WindowKeyModifiers,
    /// How many of this frame's text events arrived before the key went down.
    pub text_before: usize,
    /// The `sequence` the next pointer-button edge would take when the key
    /// went down: the edges numbered below it arrived first.
    pub pointer_sequence: usize,
    /// Order among keyboard events in this frame.
    pub key_sequence: usize,
    /// Whether the key was already held, so this press is an auto-repeat.
    pub repeat: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WindowKeyModifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

/// One window's retained input facts for the current frame.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowInputFrame {
    window: WindowId,
    focused: bool,
    focus_lost: bool,
    pointers: BTreeMap<PointerId, WindowPointer>,
    pointer_sequence: usize,
    key_sequence: usize,
    keys_held: BTreeSet<String>,
    key_transitions: Vec<WindowKeyTransition>,
    key_presses: Vec<WindowKeyPress>,
    text: WindowTextInput,
    /// For each text event, the `sequence` the next pointer-button edge would
    /// have taken when it arrived.
    text_pointer_sequences: Vec<usize>,
    clipboard: WindowClipboardExchange,
    dropped_files: Vec<String>,
}

impl WindowInputFrame {
    pub fn new(window: WindowId) -> Self {
        Self {
            window,
            focused: true,
            focus_lost: false,
            pointers: BTreeMap::new(),
            pointer_sequence: 0,
            key_sequence: 0,
            keys_held: BTreeSet::new(),
            key_transitions: Vec::new(),
            key_presses: Vec::new(),
            text: WindowTextInput::default(),
            text_pointer_sequences: Vec::new(),
            clipboard: WindowClipboardExchange::default(),
            dropped_files: Vec::new(),
        }
    }

    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    /// Whether this window lost focus inside this frame. The keys it held were
    /// released in the same frame, so none stays stuck down while another
    /// window owns the keyboard. A pointer button stays held: the platform
    /// keeps following a pointer that pressed here until it lets go, and
    /// reports that release here. A held pointer that is outside the window
    /// without focus lets go outside instead, since the platform may give
    /// its release to another window.
    pub fn focus_lost(&self) -> bool {
        self.focus_lost
    }

    pub fn pointer(&self, id: PointerId) -> Option<&WindowPointer> {
        self.pointers.get(&id)
    }

    pub fn pointers(&self) -> impl Iterator<Item = &WindowPointer> {
        self.pointers.values()
    }

    /// Mouse cursor position in physical window pixels, once the platform has
    /// reported one.
    pub fn cursor_position(&self) -> Option<[f32; 2]> {
        self.pointer(PointerId::MOUSE).map(WindowPointer::position)
    }

    /// Mouse buttons currently held.
    pub fn buttons(&self) -> PointerButtons {
        self.pointer(PointerId::MOUSE)
            .map_or(PointerButtons::EMPTY, WindowPointer::buttons)
    }

    /// Wheel movement accumulated over this frame by the mouse cursor, as it
    /// was reported. See [`WindowPointer::wheel`].
    pub fn wheel(&self) -> [f32; 2] {
        self.pointer(PointerId::MOUSE).map_or([0.0, 0.0], WindowPointer::wheel)
    }

    /// How far the mouse cursor's wheel carries content this frame, in logical
    /// pixels on a window drawn at `scale_factor`. See
    /// [`WindowPointer::wheel_travel`].
    pub fn wheel_travel(&self, scale_factor: f32) -> [f32; 2] {
        self.pointer(PointerId::MOUSE)
            .map_or([0.0, 0.0], |pointer| pointer.wheel_travel(scale_factor))
    }

    /// How far the mouse itself moved this frame, as it was reported. See
    /// [`WindowPointer::motion`].
    pub fn motion(&self) -> [f32; 2] {
        self.pointer(PointerId::MOUSE).map_or([0.0, 0.0], WindowPointer::motion)
    }

    /// Key edges reported inside this frame, in arrival order.
    pub fn key_transitions(&self) -> &[WindowKeyTransition] {
        &self.key_transitions
    }

    /// Keys that went down inside this frame, auto-repeats included, in
    /// arrival order.
    pub fn key_presses(&self) -> &[WindowKeyPress] {
        &self.key_presses
    }

    pub fn is_key_held(&self, control_path: &str) -> bool {
        self.keys_held.contains(control_path)
    }

    pub fn keys_held(&self) -> impl Iterator<Item = &str> {
        self.keys_held.iter().map(String::as_str)
    }

    pub fn modifiers(&self) -> WindowKeyModifiers {
        let held = |left, right| self.is_key_held(left) || self.is_key_held(right);
        WindowKeyModifiers {
            control: held("Keyboard/ControlLeft", "Keyboard/ControlRight"),
            shift: held("Keyboard/ShiftLeft", "Keyboard/ShiftRight"),
            alt: held("Keyboard/AltLeft", "Keyboard/AltRight"),
            meta: held("Keyboard/MetaLeft", "Keyboard/MetaRight"),
        }
    }

    /// Modifier context of the most recent pressed ordinary key. Pointer
    /// consumers use `modifiers()` instead: released keys do not remain held.
    pub fn keyboard_modifiers(&self) -> WindowKeyModifiers {
        self.key_transitions
            .iter()
            .rev()
            .find(|edge| {
                edge.pressed
                    && !matches!(
                        edge.control_path.as_str(),
                        "Keyboard/ControlLeft"
                            | "Keyboard/ControlRight"
                            | "Keyboard/ShiftLeft"
                            | "Keyboard/ShiftRight"
                            | "Keyboard/AltLeft"
                            | "Keyboard/AltRight"
                            | "Keyboard/MetaLeft"
                            | "Keyboard/MetaRight"
                    )
            })
            .map_or_else(|| self.modifiers(), |edge| edge.modifiers)
    }

    /// Text the platform committed to this window inside this frame.
    pub fn committed_text(&self) -> &str {
        self.text.committed()
    }

    /// Text events reported inside this frame, in arrival order.
    pub fn text_events(&self) -> &[WindowTextEvent] {
        self.text.events()
    }

    /// For each of [`Self::text_events`], the `sequence` the next
    /// pointer-button edge would have taken when it arrived: the edges
    /// numbered below it arrived first.
    pub fn text_pointer_sequences(&self) -> &[usize] {
        &self.text_pointer_sequences
    }

    /// The uncommitted composition this window holds. It survives across
    /// frames until the platform commits or ends it, or focus leaves.
    pub fn composition(&self) -> &WindowComposition {
        self.text.composition()
    }

    /// The paths of the files and folders dropped on this window inside this
    /// frame, in the order the platform reported them.
    pub fn dropped_files(&self) -> &[String] {
        &self.dropped_files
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
        self.pointer_sequence = 0;
        self.key_sequence = 0;
        self.key_transitions.clear();
        self.key_presses.clear();
        for pointer in self.pointers.values_mut() {
            pointer.begin_frame();
        }
        self.text.begin_frame();
        self.text_pointer_sequences.clear();
        self.clipboard.begin_frame();
        self.dropped_files.clear();
    }

    /// Fold one backend event into this frame. Events that carry no input fact
    /// (resize, minimize, close) are ignored here; `Windows` owns them.
    pub fn ingest(&mut self, kind: &WindowEventKind) {
        match kind {
            WindowEventKind::Focused(true) => self.focused = true,
            WindowEventKind::Focused(false) => self.lose_focus(),
            WindowEventKind::KeyboardInput { control_path, pressed } => self.set_key(control_path, *pressed),
            WindowEventKind::PointerMoved {
                pointer,
                kind,
                x,
                y,
                pressure,
            } => self.pointer_mut(*pointer, *kind).report_position([*x, *y], *pressure),
            WindowEventKind::PointerRayMoved {
                pointer,
                kind,
                origin,
                direction,
                x,
                y,
                pressure,
            } => self.pointer_mut(*pointer, *kind).report_ray_position(
                WindowPointerRay {
                    origin: *origin,
                    direction: *direction,
                },
                [*x, *y],
                *pressure,
            ),
            WindowEventKind::PointerButton {
                pointer,
                kind,
                button,
                pressed,
            } => {
                let sequence = self.pointer_sequence;
                self.pointer_sequence += 1;
                self.pointer_mut(*pointer, *kind)
                    .set_button(*button, *pressed, sequence);
            }
            WindowEventKind::PointerWheel {
                pointer,
                kind,
                unit,
                phase,
                delta_x,
                delta_y,
            } => {
                self.pointer_mut(*pointer, *kind).push_wheel(WindowWheel {
                    unit: *unit,
                    phase: *phase,
                    delta: [*delta_x, *delta_y],
                });
            }
            WindowEventKind::PointerLeft { pointer, ends_press } => {
                // A pointer this window never saw has not left it.
                if let Some(left) = self.pointers.get_mut(pointer) {
                    left.leave(*ends_press, &mut self.pointer_sequence);
                }
            }
            WindowEventKind::PointerCancel { pointer, kind } => {
                // Nor has one it never saw pressed anything to cancel.
                if let Some(cancelled) = self.pointers.get_mut(pointer) {
                    cancelled.cancel(*kind, &mut self.pointer_sequence);
                }
            }
            WindowEventKind::MouseMotion { delta_x, delta_y } => self
                .pointer_mut(PointerId::MOUSE, PointerKind::Mouse)
                .add_motion([*delta_x, *delta_y]),
            WindowEventKind::Text(event) => {
                self.text.ingest(event);
                self.place_text();
            }
            WindowEventKind::Clipboard(result) => self.clipboard.ingest(result),
            WindowEventKind::FileDropped(path) => self.dropped_files.push(path.clone()),
            WindowEventKind::Resized { .. }
            | WindowEventKind::Minimized(_)
            | WindowEventKind::CloseRequested
            | WindowEventKind::ScreenChanged => {}
        }
    }

    /// Wait for the backend's answer to one clipboard exchange this window
    /// asked for, which settles `promise` when a script's task waits on it.
    pub(crate) fn expect_clipboard(
        &mut self,
        request: WindowClipboardRequestId,
        promise: Option<WindowClipboardPromise>,
    ) {
        self.clipboard.expect(request, promise);
    }

    fn pointer_mut(&mut self, id: PointerId, kind: PointerKind) -> &mut WindowPointer {
        self.pointers.entry(id).or_insert_with(|| WindowPointer::new(id, kind))
    }

    fn set_key(&mut self, control_path: &str, pressed: bool) {
        // Platform auto-repeat re-reports a held key: one more press, but no
        // edge. A release can arrive for a key this window never saw pressed;
        // it is neither.
        let edge = if pressed {
            self.keys_held.insert(control_path.to_owned())
        } else {
            self.keys_held.remove(control_path)
        };
        let modifiers = self.modifiers();
        let key_sequence = self.key_sequence;
        self.key_sequence += 1;
        if pressed {
            self.key_presses.push(WindowKeyPress {
                control_path: control_path.to_owned(),
                modifiers,
                text_before: self.text.events().len(),
                pointer_sequence: self.pointer_sequence,
                key_sequence,
                repeat: !edge,
            });
        }
        if !edge {
            return;
        }
        self.key_transitions.push(WindowKeyTransition {
            control_path: control_path.to_owned(),
            pressed,
            modifiers,
            pointer_sequence: self.pointer_sequence,
            focus_lost_cancel: false,
            key_sequence,
            text_before: self.text.events().len(),
        });
    }

    fn lose_focus(&mut self) {
        self.focused = false;
        self.focus_lost = true;
        for control_path in std::mem::take(&mut self.keys_held) {
            self.key_transitions.push(WindowKeyTransition {
                control_path,
                pressed: false,
                modifiers: WindowKeyModifiers::default(),
                pointer_sequence: self.pointer_sequence,
                focus_lost_cancel: true,
                key_sequence: self.key_sequence,
                text_before: self.text.events().len(),
            });
            self.key_sequence += 1;
        }
        for pointer in self.pointers.values_mut() {
            pointer.lose_focus(&mut self.pointer_sequence);
        }
        self.text.lose_focus();
        self.place_text();
        self.clipboard.lose_focus();
    }

    /// Note where among the pointer-button edges the text that just arrived
    /// came.
    fn place_text(&mut self) {
        self.text_pointer_sequences
            .resize(self.text.events().len(), self.pointer_sequence);
    }
}

/// Whether an event reports a pointer, keyboard, text, clipboard, dropped
/// file or focus fact. Resize, minimize, close and a screen change belong to
/// `Windows`, not to an input frame.
fn carries_input_fact(kind: &WindowEventKind) -> bool {
    match kind {
        WindowEventKind::Focused(_)
        | WindowEventKind::KeyboardInput { .. }
        | WindowEventKind::PointerButton { .. }
        | WindowEventKind::PointerMoved { .. }
        | WindowEventKind::PointerRayMoved { .. }
        | WindowEventKind::PointerWheel { .. }
        | WindowEventKind::PointerLeft { .. }
        | WindowEventKind::PointerCancel { .. }
        | WindowEventKind::MouseMotion { .. }
        | WindowEventKind::Text(_)
        | WindowEventKind::Clipboard(_)
        | WindowEventKind::FileDropped(_) => true,
        WindowEventKind::Resized { .. }
        | WindowEventKind::Minimized(_)
        | WindowEventKind::CloseRequested
        | WindowEventKind::ScreenChanged => false,
    }
}

/// The retained input frame of every window the backend has reported input for.
#[derive(Debug, Default, Clone)]
pub struct WindowInputFrames {
    frames: BTreeMap<WindowId, WindowInputFrame>,
    next_clipboard_request: u64,
    double_click: WindowDoubleClickConfig,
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

    /// The platform's double-click limits, which every window shares.
    pub fn double_click(&self) -> WindowDoubleClickConfig {
        self.double_click
    }

    /// Take the platform's double-click limits, as the backend reads them.
    pub fn set_double_click(&mut self, config: WindowDoubleClickConfig) {
        self.double_click = config;
    }

    /// Fold one backend event into its own window's frame. No other window sees
    /// it. Events that carry no input fact never materialize a frame, so a
    /// window that only resized or closed keeps none.
    pub fn ingest(&mut self, event: &WindowEvent) {
        if !carries_input_fact(&event.kind) {
            return;
        }
        // A clipboard answer only means something to the window that asked, and
        // asking already built that window's frame. A pointer can only leave a
        // window, or have its press cancelled there, once it was reported on
        // it. None of these materializes a frame.
        if matches!(
            event.kind,
            WindowEventKind::Clipboard(_) | WindowEventKind::PointerLeft { .. } | WindowEventKind::PointerCancel { .. }
        ) {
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
    pub fn read_clipboard_text(&mut self, window: WindowId, commands: &mut WindowCommands) -> WindowClipboardRequestId {
        let request = self.begin_clipboard_request(window, None);
        commands
            .queue
            .push(WindowCommand::ReadClipboardText { id: window, request });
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
        let request = self.begin_clipboard_request(window, None);
        commands.queue.push(WindowCommand::WriteClipboardText {
            id: window,
            request,
            text: text.into(),
        });
        request
    }

    /// Record a clipboard request as pending on `window`, with the task that
    /// ends when the request does.
    pub(crate) fn begin_clipboard_task(
        &mut self,
        window: WindowId,
    ) -> (WindowClipboardRequestId, Task<WindowClipboardOutcome, WindowError>) {
        let (promise, task) = WindowClipboardPromise::new(window);
        (self.begin_clipboard_request(window, Some(promise)), task)
    }

    /// Allocate the next request id and record it as pending on `window`. Ids
    /// are unique across windows, so an answer can never be taken by a window
    /// that did not ask for it.
    fn begin_clipboard_request(
        &mut self,
        window: WindowId,
        promise: Option<WindowClipboardPromise>,
    ) -> WindowClipboardRequestId {
        self.next_clipboard_request = self.next_clipboard_request.wrapping_add(1);
        let request = WindowClipboardRequestId(self.next_clipboard_request);
        self.frames
            .entry(window)
            .or_insert_with(|| WindowInputFrame::new(window))
            .expect_clipboard(request, promise);
        request
    }

    /// Drive `window`'s mouse cursor so that, for this frame, it sits at
    /// `position` (physical window pixels) and exactly `buttons` are held.
    ///
    /// This is the virtual-device seam: a host with no platform window -- the
    /// editor's play viewport, an agent clicking in a running game, a headless
    /// test -- reports pointer facts the same way a backend does, so everything
    /// downstream reads one pointer model. Call it after
    /// [`begin_frame`](Self::begin_frame): held buttons are diffed against the
    /// retained state, so a button stays down until a later call omits it.
    pub fn drive_pointer(&mut self, window: WindowId, position: [f32; 2], buttons: &[&str]) {
        let event = |kind| WindowEvent { id: window, kind };
        self.ingest(&event(WindowEventKind::PointerMoved {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            x: position[0],
            y: position[1],
            pressure: None,
        }));
        let desired: Vec<PointerButton> = buttons
            .iter()
            .filter_map(|name| PointerButton::from_control_name(name))
            .collect();
        let held = self
            .frames
            .get(&window)
            .and_then(|frame| frame.pointer(PointerId::MOUSE))
            .map_or(PointerButtons::EMPTY, WindowPointer::buttons);
        for button in held.iter() {
            if !desired.contains(&button) {
                self.ingest(&event(WindowEventKind::PointerButton {
                    pointer: PointerId::MOUSE,
                    kind: PointerKind::Mouse,
                    button,
                    pressed: false,
                }));
            }
        }
        for button in desired {
            self.ingest(&event(WindowEventKind::PointerButton {
                pointer: PointerId::MOUSE,
                kind: PointerKind::Mouse,
                button,
                pressed: true,
            }));
        }
    }

    /// Drive a 3D ray pointer on `window` for this frame.
    #[allow(clippy::too_many_arguments)]
    pub fn drive_ray_pointer(
        &mut self,
        window: WindowId,
        pointer: PointerId,
        origin: [f32; 3],
        direction: [f32; 3],
        position: [f32; 2],
        buttons: &[&str],
    ) {
        let event = |kind| WindowEvent { id: window, kind };
        self.ingest(&event(WindowEventKind::PointerRayMoved {
            pointer,
            kind: PointerKind::Ray,
            origin,
            direction,
            x: position[0],
            y: position[1],
            pressure: None,
        }));
        let desired: Vec<PointerButton> = buttons
            .iter()
            .filter_map(|name| PointerButton::from_control_name(name))
            .collect();
        let held = self
            .frames
            .get(&window)
            .and_then(|frame| frame.pointer(pointer))
            .map_or(PointerButtons::EMPTY, WindowPointer::buttons);
        for button in held.iter() {
            if !desired.contains(&button) {
                self.ingest(&event(WindowEventKind::PointerButton {
                    pointer,
                    kind: PointerKind::Ray,
                    button,
                    pressed: false,
                }));
            }
        }
        for button in desired {
            self.ingest(&event(WindowEventKind::PointerButton {
                pointer,
                kind: PointerKind::Ray,
                button,
                pressed: true,
            }));
        }
    }

    /// Report one wheel movement on `window`'s mouse cursor for this frame,
    /// the driving counterpart to [`drive_pointer`](Self::drive_pointer).
    pub fn drive_wheel(&mut self, window: WindowId, wheel: WindowWheel) {
        self.ingest(&WindowEvent {
            id: window,
            kind: WindowEventKind::PointerWheel {
                pointer: PointerId::MOUSE,
                kind: PointerKind::Mouse,
                unit: wheel.unit,
                phase: wheel.phase,
                delta_x: wheel.delta[0],
                delta_y: wheel.delta[1],
            },
        });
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

/// Begin the next window input frame in `world`: drain [`WindowEvents`](crate::WindowEvents)
/// into [`WindowInputFrames`], then fold in `injected`, the input the host
/// makes itself. A host that runs no platform event loop calls it before each
/// run of the schedule, so the game reads what its window reported, such as
/// the answer to a clipboard request.
pub fn advance_window_input_frames(world: &mut acacia_ecs::World, injected: impl IntoIterator<Item = WindowEvent>) {
    let reported = world
        .get_resource_mut::<crate::WindowEvents>()
        .map(|mut events| std::mem::take(&mut events.queue))
        .unwrap_or_default();
    if let Some(mut frames) = world.get_resource_mut::<WindowInputFrames>() {
        frames.begin_frame();
        for event in reported.into_iter().chain(injected) {
            frames.ingest(&event);
        }
    }
}

/// Copy all retained window frames and display scales into `acacia_input_core`'s
/// window-neutral [`WindowFramesFeed`](acacia_input_core::window_feed::WindowFramesFeed).
pub fn sync_window_input_feed(world: &mut acacia_ecs::World) {
    use acacia_input_core::window_feed::*;
    let Some(frames) = world.get_resource::<WindowInputFrames>() else {
        return;
    };
    let windows_res = world.get_resource::<crate::Windows>();
    let primary_state = world.get_resource::<crate::WindowState>();
    let scale_of = |id: WindowId| -> f32 {
        if id.is_primary()
            && let Some(ws) = primary_state.as_deref()
        {
            return (ws.scale_factor as f32).max(0.0001);
        }
        windows_res
            .as_deref()
            .and_then(|windows| windows.get(id))
            .map_or(1.0, |ws| (ws.scale_factor as f32).max(0.0001))
    };
    let convert_kind = |kind: PointerKind| match kind {
        PointerKind::Mouse => FeedPointerKind::Mouse,
        PointerKind::Touch => FeedPointerKind::Touch,
        PointerKind::Pen => FeedPointerKind::Pen,
        PointerKind::Ray => FeedPointerKind::Ray,
    };
    let convert_button = |button: PointerButton| match button {
        PointerButton::Left => FeedPointerButton::Left,
        PointerButton::Right => FeedPointerButton::Right,
        PointerButton::Middle => FeedPointerButton::Middle,
        PointerButton::Back => FeedPointerButton::Back,
        PointerButton::Forward => FeedPointerButton::Forward,
        PointerButton::Other => FeedPointerButton::Other,
    };
    let convert_buttons = |buttons: PointerButtons| -> u8 {
        let mut mask = 0u8;
        if buttons.contains(PointerButton::Left) {
            mask |= 0x01;
        }
        if buttons.contains(PointerButton::Right) {
            mask |= 0x02;
        }
        if buttons.contains(PointerButton::Middle) {
            mask |= 0x04;
        }
        if buttons.contains(PointerButton::Back) {
            mask |= 0x08;
        }
        if buttons.contains(PointerButton::Forward) {
            mask |= 0x10;
        }
        mask
    };
    let convert_sample = |sample: WindowPointerSample| FeedPointerSample {
        position: sample.position,
        buttons_mask: convert_buttons(sample.buttons),
        pressure: sample.pressure,
        outside: sample.outside,
        ray: sample.ray.map(|ray| FeedPointerRay {
            origin: ray.origin,
            direction: ray.direction,
        }),
    };
    let convert_modifiers = |modifiers: WindowKeyModifiers| FeedKeyModifiers {
        control: modifiers.control,
        shift: modifiers.shift,
        alt: modifiers.alt,
        meta: modifiers.meta,
    };
    let convert_text = |event: &WindowTextEvent| match event {
        WindowTextEvent::CompositionStarted => FeedTextEvent::CompositionStarted,
        WindowTextEvent::CompositionUpdated { text, selection } => FeedTextEvent::CompositionUpdated {
            text: text.clone(),
            selection: *selection,
        },
        WindowTextEvent::Committed(text) => FeedTextEvent::Committed(text.clone()),
        WindowTextEvent::KeyText(text) => FeedTextEvent::KeyText(text.clone()),
        WindowTextEvent::CompositionEnded => FeedTextEvent::CompositionEnded,
    };

    let double_click = FeedDoubleClick {
        interval_secs: frames.double_click().interval_secs,
        slop_logical: frames.double_click().slop_logical,
    };
    let out_windows: Vec<WindowFeedFrame> = frames
        .iter()
        .map(|(window_id, frame)| WindowFeedFrame {
            window: window_id.value(),
            scale_factor: scale_of(window_id),
            focused: frame.focused(),
            focus_lost: frame.focus_lost(),
            keyboard_modifiers: convert_modifiers(frame.keyboard_modifiers()),
            current_modifiers: convert_modifiers(frame.modifiers()),
            key_transitions: frame
                .key_transitions()
                .iter()
                .map(|edge| FeedKeyTransition {
                    control_path: edge.control_path.clone(),
                    pressed: edge.pressed,
                    modifiers: convert_modifiers(edge.modifiers),
                    pointer_sequence: edge.pointer_sequence,
                    key_sequence: edge.key_sequence,
                    text_before: edge.text_before,
                    focus_lost_cancel: edge.focus_lost_cancel,
                })
                .collect(),
            key_presses: frame
                .key_presses()
                .iter()
                .map(|press| FeedKeyPress {
                    control_path: press.control_path.clone(),
                    modifiers: convert_modifiers(press.modifiers),
                    text_before: press.text_before,
                    pointer_sequence: press.pointer_sequence,
                    key_sequence: press.key_sequence,
                    repeat: press.repeat,
                })
                .collect(),
            text_events: frame.text_events().iter().map(convert_text).collect(),
            text_pointer_sequences: frame.text_pointer_sequences().to_vec(),
            composition: FeedComposition {
                active: frame.composition().is_active(),
                preedit: frame.composition().preedit().to_owned(),
                selection: frame.composition().selection(),
            },
            pointers: frame
                .pointers()
                .map(|pointer| FeedPointer {
                    id: pointer.id().0,
                    kind: convert_kind(pointer.kind()),
                    frame_start: convert_sample(pointer.frame_start()),
                    transitions: pointer
                        .transitions()
                        .iter()
                        .map(|edge| FeedPointerTransition {
                            sequence: edge.sequence,
                            button: convert_button(edge.button),
                            pressed: edge.pressed,
                            canceled: edge.canceled,
                            sample: convert_sample(edge.sample),
                        })
                        .collect(),
                    sample: convert_sample(pointer.sample()),
                    wheels: pointer
                        .wheels()
                        .iter()
                        .map(|wheel| FeedWheel {
                            unit: match wheel.unit {
                                WindowWheelUnit::Lines => FeedWheelUnit::Lines,
                                WindowWheelUnit::Pixels => FeedWheelUnit::Pixels,
                            },
                            phase: match wheel.phase {
                                WindowWheelPhase::Started => FeedWheelPhase::Started,
                                WindowWheelPhase::Moved => FeedWheelPhase::Moved,
                                WindowWheelPhase::Ended => FeedWheelPhase::Ended,
                                WindowWheelPhase::Cancelled => FeedWheelPhase::Cancelled,
                            },
                            delta: wheel.delta,
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();

    drop(frames);
    drop(windows_res);
    drop(primary_state);

    if let Some(mut feed) = world.get_resource_mut::<WindowFramesFeed>() {
        feed.windows = out_windows;
        feed.double_click = double_click;
    } else {
        world.insert_resource(WindowFramesFeed {
            windows: out_windows,
            double_click,
            ..WindowFramesFeed::default()
        });
    }
}

#[cfg(test)]
#[path = "tests/input/mod.rs"]
mod tests;
