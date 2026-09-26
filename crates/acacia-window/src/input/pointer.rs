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
    /// Whether the pointer had left the window. Its position is the last one
    /// reported inside, and it is over nothing there.
    pub outside: bool,
}

/// What one wheel report counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowWheelUnit {
    /// Lines, which is what a wheel that clicks through notches reports.
    Lines,
    /// Physical window pixels, which is what a trackpad reports.
    Pixels,
}

impl WindowWheelUnit {
    /// How far one line carries content, in logical pixels.
    pub const LINE: f32 = 60.0;
}

/// Retained facts for one pointer on one window.
///
/// `position`, `buttons` and whether the pointer is outside survive across
/// frames; `transitions`, the wheel, and `moved` describe only the current
/// frame and are reset by [`crate::WindowInputFrame::begin_frame`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindowPointer {
    id: WindowPointerId,
    kind: WindowPointerKind,
    position: [f32; 2],
    frame_start: WindowPointerSample,
    reported_pressure: Option<f32>,
    buttons: WindowMouseButtons,
    transitions: Vec<WindowButtonTransition>,
    wheel_lines: [f32; 2],
    wheel_pixels: [f32; 2],
    moved: bool,
    outside: bool,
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
            wheel_lines: [0.0, 0.0],
            wheel_pixels: [0.0, 0.0],
            moved: false,
            outside: false,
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
            outside: self.outside,
        }
    }

    /// Record one position report, with the force the device sent alongside it.
    /// A pointer reported at a position is inside the window again.
    pub(super) fn report_position(&mut self, position: [f32; 2], pressure: Option<f32>) {
        self.position = position;
        self.moved = true;
        self.outside = false;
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

    /// Whether the pointer has left the window. It keeps the last position it
    /// was reported at, over nothing, until it is reported inside again.
    pub fn is_outside(&self) -> bool {
        self.outside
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

    /// Wheel movement accumulated over this frame, as it was reported: lines
    /// and pixels are added together, whichever unit each report counted in.
    pub fn wheel(&self) -> [f32; 2] {
        [
            self.wheel_lines[0] + self.wheel_pixels[0],
            self.wheel_lines[1] + self.wheel_pixels[1],
        ]
    }

    /// How far this frame's wheel movement carries content, in logical pixels
    /// on a window drawn at `scale_factor`.
    ///
    /// A line carries [`WindowWheelUnit::LINE`] at any scale, and a pixel is
    /// the physical pixel it was reported as. The sign is the platform's: a
    /// positive travel moves the content right and down.
    pub fn wheel_travel(&self, scale_factor: f32) -> [f32; 2] {
        [0, 1].map(|axis| {
            self.wheel_lines[axis] * WindowWheelUnit::LINE + self.wheel_pixels[axis] / scale_factor
        })
    }

    /// Add one wheel report to this frame's accumulation.
    pub(super) fn accumulate_wheel(&mut self, unit: WindowWheelUnit, delta: [f32; 2]) {
        let wheel = match unit {
            WindowWheelUnit::Lines => &mut self.wheel_lines,
            WindowWheelUnit::Pixels => &mut self.wheel_pixels,
        };
        wheel[0] += delta[0];
        wheel[1] += delta[1];
    }

    pub(super) fn begin_frame(&mut self) {
        self.transitions.clear();
        self.wheel_lines = [0.0, 0.0];
        self.wheel_pixels = [0.0, 0.0];
        self.moved = false;
        self.frame_start = self.sample();
    }

    /// The pointer left the window.
    ///
    /// A pointer holding a button stays the window's until it lets go, so
    /// leaving means nothing yet -- unless `ends_press` says leaving ended the
    /// press, which releases every button outside. A pointer holding nothing
    /// is over nothing from here on.
    pub(super) fn leave(&mut self, ends_press: bool, sequence: &mut usize) {
        if !ends_press && !self.buttons.is_empty() {
            return;
        }
        self.outside = true;
        self.release_all(sequence);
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
