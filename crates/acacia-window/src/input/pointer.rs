//! Per-window pointer identity and the facts one pointer carries.
//!
//! A window's pointers are its mouse cursor plus every touch contact and pen
//! the platform reports for it. Each keeps its own identity, position, held
//! buttons and pressure; nothing collapses a contact onto the cursor.

use crate::WindowMouseButton;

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

    /// The raw control name gameplay input knows this button by. A button the
    /// platform could not name has no control and reports `None`.
    pub fn control_name(self) -> Option<&'static str> {
        match self {
            Self::Left => Some("LeftButton"),
            Self::Right => Some("RightButton"),
            Self::Middle => Some("MiddleButton"),
            Self::Other => None,
        }
    }

    /// The button one raw control name means, for a host that drives a window
    /// by name rather than by platform event.
    pub fn from_control_name(name: &str) -> Option<Self> {
        match name {
            "LeftButton" => Some(Self::Left),
            "RightButton" => Some(Self::Right),
            "MiddleButton" => Some(Self::Middle),
            _ => None,
        }
    }
}

/// One pointer-button edge reported inside the frame, in arrival order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowButtonTransition {
    pub button: WindowMouseButton,
    pub pressed: bool,
    /// Arrival order among this window's pointer-button edges.
    pub sequence: usize,
    /// Pointer state at this edge, before a later event can move it elsewhere.
    pub sample: WindowPointerSample,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct WindowPointerSample {
    pub position: [f32; 2],
    pub buttons: WindowMouseButtons,
    pub pressure: f32,
}

/// Retained facts for one pointer on one window.
///
/// `position` and `buttons` survive across frames; `transitions`, `wheel`, and
/// `moved` describe only the current frame and are reset by
/// [`crate::WindowInputFrame::begin_frame`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindowPointer {
    id: WindowPointerId,
    kind: WindowPointerKind,
    position: [f32; 2],
    frame_start: WindowPointerSample,
    reported_pressure: Option<f32>,
    buttons: WindowMouseButtons,
    transitions: Vec<WindowButtonTransition>,
    wheel: [f32; 2],
    moved: bool,
}

impl WindowPointer {
    pub(super) fn new(id: WindowPointerId, kind: WindowPointerKind) -> Self {
        Self {
            id,
            kind,
            position: [0.0, 0.0],
            frame_start: WindowPointerSample::default(),
            reported_pressure: None,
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

    /// Retained state before this frame received its first event.
    pub fn frame_start(&self) -> WindowPointerSample {
        self.frame_start
    }

    pub fn sample(&self) -> WindowPointerSample {
        WindowPointerSample {
            position: self.position,
            buttons: self.buttons,
            pressure: self.pressure(),
        }
    }

    /// Record one position report, with the force the device sent alongside it.
    pub(super) fn report_position(&mut self, position: [f32; 2], pressure: Option<f32>) {
        self.position = position;
        self.moved = true;
        if let Some(pressure) = pressure {
            self.reported_pressure = Some(pressure.clamp(0.0, 1.0));
        }
    }

    /// Movement inside this frame, in physical window pixels: the distance
    /// from where the pointer stood when the frame opened to where it stands
    /// now. A pointer that did not move reports `[0.0, 0.0]`.
    pub fn delta(&self) -> [f32; 2] {
        [
            self.position[0] - self.frame_start.position[0],
            self.position[1] - self.frame_start.position[1],
        ]
    }

    /// Contact pressure in `[0, 1]`.
    ///
    /// A device with a force sensor (touch, pen) reports its own value. A
    /// device without one has no pressure to report, so a held button reads as
    /// full pressure and an idle pointer as none -- the same rule every
    /// consumer would otherwise reinvent.
    pub fn pressure(&self) -> f32 {
        match self.reported_pressure {
            Some(pressure) => pressure,
            None if self.buttons.is_empty() => 0.0,
            None => 1.0,
        }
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

    /// Add one wheel report to this frame's accumulation.
    pub(super) fn accumulate_wheel(&mut self, delta: [f32; 2]) {
        self.wheel[0] += delta[0];
        self.wheel[1] += delta[1];
    }

    pub(super) fn begin_frame(&mut self) {
        self.transitions.clear();
        self.wheel = [0.0, 0.0];
        self.moved = false;
        self.frame_start = self.sample();
    }

    pub(super) fn set_button(&mut self, button: WindowMouseButton, pressed: bool, sequence: usize) {
        // A platform may repeat a press it already reported; only a real state
        // change is an edge.
        if self.buttons.contains(button) == pressed {
            return;
        }
        if pressed {
            self.buttons.insert(button);
        } else {
            self.buttons.remove(button);
            // A contact that lifted presses nothing: the force it last
            // reported belongs to the contact that ended, not to the pointer
            // resting at that position.
            if self.buttons.is_empty() {
                self.reported_pressure = None;
            }
        }
        self.transitions.push(WindowButtonTransition {
            button,
            pressed,
            sequence,
            sample: self.sample(),
        });
    }

    pub(super) fn release_all(&mut self, sequence: &mut usize) {
        for button in self.buttons.iter() {
            self.set_button(button, false, *sequence);
            *sequence += 1;
        }
        self.reported_pressure = None;
    }
}
